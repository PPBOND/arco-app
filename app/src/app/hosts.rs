//! Computers: pairing over the local network or a relay, connecting, and removing them.

use super::*;

impl App {
    pub(super) fn connect(&mut self, host_id: &str) {
        self.disconnect();
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let Some(record) = runtime.book.get(host_id).cloned() else {
            return;
        };
        let credential = match runtime.secrets.load(&record.id) {
            Ok(Some(credential)) => credential,
            Ok(None) => {
                if record.relay.is_none() {
                    self.state.pair = PairForm {
                        link: record.origin.to_string(),
                        device_name: record.device_name.clone(),
                        ..Default::default()
                    };
                }
                self.state.toast(
                    tr!(
                        "这台手机没有与这台电脑的有效配对，请移除后重新配对。",
                        "This phone has no valid pairing for that host. Remove it and pair again."
                    ),
                    true,
                );
                return;
            }
            Err(error) => {
                self.state.toast(
                    trf!(
                        "无法读取保存的凭据：{error}",
                        "Could not read the saved credential: {error}"
                    ),
                    true,
                );
                return;
            }
        };
        let route = match route_for(&record, credential) {
            Ok(route) => route,
            Err(error) => {
                self.state.toast(error, true);
                return;
            }
        };
        runtime.generation += 1;
        let connection = Connection::start_buffered(
            route,
            format!("arco-mobile/{}", env!("CARGO_PKG_VERSION")),
            runtime.device_model.clone(),
            SignalToUI::set_ui_signal,
        );
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                self.state.toast(
                    trf!(
                        "无法建立连接：{error}",
                        "Could not start the connection: {error}"
                    ),
                    true,
                );
                return;
            }
        };
        let mut session = Session::new(&record.device_id);
        let mut store = DraftStore::new(&runtime.data_dir, &record.id);
        let (drafts, problem) = store.load();
        // Drafts a failed write left in memory are all of this host's drafts as they were at
        // that disconnect: the file is older and may still hold drafts cleared since. They are
        // what the next save writes.
        let unsaved = runtime.unsaved.remove(&record.id);
        let leftover = unsaved.is_some();
        // Saved drafts that cannot be read hold the session's drafts until a save reads them;
        // what was read of them is not all of them, so none of it is used.
        let held = unsaved.is_none() && store.is_held();
        let drafts = unsaved.unwrap_or(drafts);
        // Messages saved on their way back go into their drafts now; the next save writes them
        // there.
        let returned = drafts.values().any(|draft| !draft.returning.is_empty());
        if held {
            session.hold_drafts();
        } else {
            session.import_drafts(drafts);
        }
        runtime.saved_revision = (problem.is_none() && !leftover && !returned && !held)
            .then(|| session.drafts_revision());
        runtime.drafts = Some(store);
        runtime.save_reported = false;
        runtime.connection = Some(connection);
        runtime.labeled = false;
        runtime.rejection_handled = false;
        self.state.active = Some(Active { record, session });
        self.state.expanded = Default::default();
        self.state.reset_to(Screen::Hosts);
        self.state.show(Tab::Sessions.screen());
        if let Some(problem) = problem {
            self.state.toast(problem, true);
        }
    }

    pub(super) fn disconnect(&mut self) {
        // What the host may already have done settles before the session goes: content of
        // edits on their way returns to the drafts saved next, and the user is told to check.
        if let Some(session) = self.state.session_mut() {
            session.settle_unanswered();
            let notices = session.take_notices();
            self.show_notices(&notices);
        }
        if let Err(error) = self.save_drafts(false) {
            self.keep_unsaved_drafts(error);
        }
        if let Some(runtime) = self.runtime.as_mut() {
            // Dropping stops the thread without waiting for it.
            runtime.connection = None;
            runtime.generation += 1;
            runtime.drafts = None;
            runtime.saved_revision = None;
        }
        self.state.active = None;
        self.state.confirm = None;
        self.state.picker = None;
        self.state.questions = None;
        self.state.attach_to = None;
        self.state.image_for = None;
        self.state.work.menu = None;
        self.state.work.prompt = None;
    }

    pub(super) fn remove_host(&mut self, host_id: &str) {
        // A relay pairing the computer never confirmed has no device to revoke there.
        let ready_here = self.state.active.as_ref().is_some_and(|active| {
            active.record.id == host_id
                && active.session.link() == &Link::Ready
                && !active.session.device_id().is_empty()
        });
        if ready_here {
            // The host forgets the device first; the local copy goes once it confirms.
            let result = self.state.session_mut().map(|session| session.revoke());
            self.report(result);
            return;
        }
        if self
            .state
            .active
            .as_ref()
            .is_some_and(|active| active.record.id == host_id)
        {
            self.disconnect();
        }
        match self.forget_host(host_id) {
            Ok(()) => self.state.toast(
                tr!(
                    "已从这台手机移除。在电脑的「远程访问」里撤销之前，电脑仍会列出这台设备。",
                    "Removed from this phone. The host still lists the device until you revoke it there under Remote access."
                ),
                false,
            ),
            Err(error) => self.state.toast(error, true),
        }
    }

    /// Deletes the host's credential, record and drafts on this phone. On failure the host
    /// stays listed, so removing it again retries.
    pub(super) fn forget_host(&mut self, host_id: &str) -> Result<(), String> {
        let Some(runtime) = self.runtime.as_mut() else {
            return Ok(());
        };
        let removed = runtime.book.remove(host_id, runtime.secrets.as_ref());
        self.state.hosts = runtime.book.hosts().to_vec();
        if let Err(error) = removed {
            return Err(trf!(
                "没能从这台手机移除这台电脑：{error}。请重试。",
                "Could not remove the host from this phone: {error}. Try again."
            ));
        }
        self.state.reset_to(Screen::Hosts);
        runtime.unsaved.remove(host_id);
        DraftStore::new(&runtime.data_dir, host_id)
            .remove()
            .map_err(|error| {
                trf!(
                    "电脑已移除，但它保存的草稿没能删除：{error}",
                    "The host was removed, but its saved drafts could not be deleted: {error}"
                )
            })
    }

    pub(super) fn submit_pairing(&mut self) {
        if self.state.pair.is_relay() {
            self.submit_relay_pairing();
            return;
        }
        let Some(runtime) = self.runtime.as_ref() else {
            return;
        };
        let generation = self.state.pair_generation;
        let form = &mut self.state.pair;
        if form.busy {
            return;
        }
        let link = match pairing::parse_link(&form.link) {
            Ok(link) => link,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        if link.origin.is_insecure() && !form.trusts(&link.origin) {
            form.error = Some(
                tr!(
                    "请先确认你信任这个网络。",
                    "Confirm that you trust this network first."
                )
                .into(),
            );
            return;
        }
        let code = match pairing::normalize_code(&form.code) {
            Ok(code) => code,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        let device_name = match pairing::normalize_device_name(&form.device_name) {
            Ok(name) => name,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        let probe = HostRecord {
            id: String::new(),
            origin: link.origin.clone(),
            relay: None,
            label: String::new(),
            device_name: String::new(),
            device_id: String::new(),
            paired_at: 0,
            last_connected_at: None,
        };
        if runtime.book.find_same(&probe).is_some() {
            form.error = Some(already_paired().into());
            return;
        }
        let attempt = format!("{}|{code}|{device_name}", link.origin);
        let proposal = match &form.proposal {
            Some((key, proposal)) if *key == attempt => proposal.clone(),
            _ => {
                let proposal = random::proposed_session();
                form.proposal = Some((attempt, proposal.clone()));
                proposal
            }
        };
        form.busy = true;
        form.error = None;
        let sender = runtime.sender.clone();
        let origin = link.origin;
        let request = PairRequest {
            code,
            device_name: device_name.clone(),
            proposed_session: proposal,
        };
        std::thread::spawn(move || {
            let result = net::pair(&Endpoint::new(origin.clone()), &request);
            let _ = sender.send(Inbound::Paired {
                origin,
                device_name,
                generation,
                result,
            });
            SignalToUI::set_ui_signal();
        });
    }

    /// A pairing answer. The host already lists the device when it succeeded, so the pairing is
    /// always kept; only the form that asked, still on screen, connects to it.
    pub(super) fn on_paired(
        &mut self,
        cx: &mut Cx,
        origin: HostOrigin,
        device_name: String,
        generation: u64,
        result: Result<AuthSession, PairFailure>,
    ) {
        let current = generation == self.state.pair_generation && self.state.screen == Screen::Pair;
        if current {
            self.state.pair.busy = false;
        }
        let session = match result {
            Ok(session) => session,
            Err(failure) => {
                if current {
                    self.state.pair.error = Some(failure.to_string());
                }
                return;
            }
        };
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let Some(device_id) = pairing::device_id(&session.session).map(str::to_owned) else {
            return;
        };
        let record = HostRecord {
            id: random::hex(8),
            label: origin.host().to_owned(),
            origin,
            relay: None,
            device_name,
            device_id,
            paired_at: now_ms(),
            last_connected_at: None,
        };
        if let Err(error) =
            runtime
                .book
                .add(record.clone(), &session.session, runtime.secrets.as_ref())
        {
            let text = trf!(
                "电脑已与这台手机配对，但保存配对失败：{error}。请在电脑上撤销这台设备。",
                "The host paired this phone, but saving the pairing failed: {error}. Revoke the device on the host."
            );
            if current {
                self.state.pair.error = Some(text);
            } else {
                self.state.toast(text, true);
            }
            return;
        }
        self.state.hosts = runtime.book.hosts().to_vec();
        if current {
            self.state.pair = PairForm {
                device_name: default_device_name(cx),
                ..Default::default()
            };
            self.connect(&record.id);
        } else {
            self.state.toast(
                trf!(
                    "已与 {} 配对，可在电脑列表中找到。",
                    "Paired with {}. It is in the list of hosts.",
                    record.origin
                ),
                false,
            );
        }
    }

    /// Pairs through a relay: saves the new device key first, so a lost answer can be completed
    /// by the next connection, then runs the handshake off the UI thread.
    pub(super) fn submit_relay_pairing(&mut self) {
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let generation = self.state.pair_generation;
        let form = &mut self.state.pair;
        if form.busy {
            return;
        }
        let invitation = match relay::parse_invitation(&form.link) {
            Ok(invitation) => invitation,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        let target = invitation.target();
        let Ok(origin) = HostOrigin::parse(&target.origin) else {
            form.error = Some(relay::InvalidInvitation.to_string());
            return;
        };
        let record = HostRecord {
            id: random::hex(8),
            // Replaced by the computer's host name on the first connection.
            label: tr!("新电脑", "New computer").to_owned(),
            origin,
            relay: Some(RelayHost {
                host_key: target.host_key.clone(),
            }),
            device_name: String::new(),
            device_id: String::new(),
            paired_at: now_ms(),
            last_connected_at: None,
        };
        if runtime.book.find_same(&record).is_some() {
            form.error = Some(already_paired().into());
            return;
        }
        let secret = match RelaySecret::generate(&target.route) {
            Ok(secret) => secret,
            Err(error) => {
                form.error = Some(trf!(
                    "无法生成设备密钥：{error}",
                    "Could not create the device key: {error}"
                ));
                return;
            }
        };
        // Nothing is sent before the key and the record are stored.
        if let Err(error) =
            runtime
                .book
                .add(record.clone(), &secret.encode(), runtime.secrets.as_ref())
        {
            form.error = Some(trf!(
                "无法保存配对：{error}",
                "Could not save the pairing: {error}"
            ));
            return;
        }
        self.state.hosts = runtime.book.hosts().to_vec();
        // The invitation is single-use and secret: it leaves the form now.
        form.link.clear();
        form.busy = true;
        form.relaying = true;
        form.error = None;
        form.code_groups = None;
        let sender = runtime.sender.clone();
        let host_id = record.id;
        std::thread::spawn(move || {
            let code_sender = sender.clone();
            let code_host = host_id.clone();
            let result = relay::pair(invitation, &secret.key, move |code| {
                let _ = code_sender.send(Inbound::RelayCode {
                    host_id: code_host,
                    generation,
                    code,
                });
                SignalToUI::set_ui_signal();
            });
            let _ = sender.send(Inbound::RelayPaired {
                host_id,
                generation,
                result,
            });
            SignalToUI::set_ui_signal();
        });
    }

    /// The computer's answer to a relay pairing. An approval is always recorded; only the form
    /// that asked, still on screen, connects to it.
    pub(super) fn on_relay_paired(
        &mut self,
        cx: &mut Cx,
        host_id: &str,
        generation: u64,
        result: Result<String, RelayPairFailure>,
    ) {
        let current = generation == self.state.pair_generation && self.state.screen == Screen::Pair;
        if current {
            self.state.pair.busy = false;
            self.state.pair.relaying = false;
            self.state.pair.code_groups = None;
        }
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let device_id = match result {
            Ok(device_id) => device_id,
            Err(failure) => {
                let mut text = failure.to_string();
                if matches!(failure, RelayPairFailure::Unreachable(_)) {
                    // Nothing reached the computer: no grant can exist, so the new key goes.
                    let removed = runtime.book.remove(host_id, runtime.secrets.as_ref());
                    self.state.hosts = runtime.book.hosts().to_vec();
                    if let Err(error) = removed {
                        text = trf!(
                            "{text}（这条待确认记录没能删除：{error}）",
                            "{text} (The waiting record could not be removed: {error})"
                        );
                    }
                }
                // Otherwise the record stays, marked as waiting: the computer may have approved.
                if current {
                    self.state.pair.error = Some(text);
                } else {
                    self.state.toast(text, true);
                }
                return;
            }
        };
        let saved = runtime
            .book
            .update(host_id, |host| host.device_id = device_id);
        self.state.hosts = runtime.book.hosts().to_vec();
        if let Err(error) = saved {
            self.state.toast(
                trf!(
                    "电脑已允许，但保存结果失败：{error}。点这台电脑即可完成连接。",
                    "The computer allowed this phone, but saving that failed: {error}. Tap the computer to finish."
                ),
                true,
            );
        }
        if current {
            self.state.pair = PairForm {
                device_name: default_device_name(cx),
                ..Default::default()
            };
            self.connect(host_id);
        } else {
            self.state.toast(
                tr!(
                    "电脑已允许这台手机，可在电脑列表中连接。",
                    "The computer allowed this phone. Connect from the list."
                ),
                false,
            );
        }
    }
}

/// How to reach a saved computer with its stored credential.
pub(super) fn route_for(record: &HostRecord, credential: String) -> Result<Route, String> {
    let Some(relay) = &record.relay else {
        return Ok(Route::Direct {
            endpoint: Endpoint::new(record.origin.clone()),
            session: credential,
        });
    };
    let damaged = || {
        tr!(
            "这台电脑的配对记录已损坏，请移除后重新配对。",
            "The pairing record of this computer is damaged. Remove it and pair again."
        )
        .to_owned()
    };
    let secret = RelaySecret::decode(&credential).ok_or_else(damaged)?;
    drop(credential);
    let target = secret.target(&record.origin.to_string(), &relay.host_key)?;
    Ok(Route::Relay(RelayRoute {
        target,
        key: secret.key,
        device_id: (!record.device_id.is_empty()).then(|| record.device_id.clone()),
    }))
}

pub(super) fn already_paired() -> &'static str {
    tr!(
        "这台电脑已经在列表里了。要重新配对，请先移除它。",
        "This computer is already in the list. Remove it first to pair again."
    )
}
