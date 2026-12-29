//! What frames every screen: the header, the palette, the safe area, dialogs and the crash notice.

use super::*;

impl App {
    /// Says once that the last run ended by itself, and keeps the reason for the settings page.
    pub(super) fn check_last_exit(&mut self, cx: &Cx, data_dir: &std::path::Path) {
        let known = crate::diagnostics::load(data_dir);
        let exits = platform::exits(known.as_ref().map_or(0, |report| report.time));
        // The activity writes next to the app's own folder.
        let java_dir = data_dir.parent().unwrap_or(data_dir);
        let found = crate::diagnostics::collect(data_dir, java_dir, &platform::about(cx), &exits);
        if found.is_some() {
            self.state.toast(
                tr!(
                    "上次运行异常退出，原因已保存，可在“设置 → 关于”里复制。",
                    "The app ended unexpectedly last time. Copy the reason from Settings → About."
                ),
                false,
            );
        }
        self.state.exit_report = found.or(known);
    }

    /// Follows the chosen appearance and text size.
    pub(super) fn apply_look(&mut self, cx: &mut Cx) {
        let prefs = self.state.work.prefs;
        let dark = prefs.appearance.resolve(platform::system_dark());
        if style::is_dark() == dark && self.text_size == prefs.text_size {
            return;
        }
        style::set_dark(dark);
        self.text_size = prefs.text_size;
        crate::text_scale::link(cx, prefs.text_size);
        self.state.revision += 1;
        let (palette, theme) = if dark {
            (live_id!(arco_dark), live_id!(theme_desktop_dark))
        } else {
            (live_id!(arco_light), live_id!(theme_desktop_light))
        };
        cx.link(live_id!(arco_palette), palette);
        cx.link(live_id!(theme), theme);
        // Reapply the live templates in place, including recycled PortalList rows.
        cx.live_expand();
        self.update_main(cx);
        self.header_desk = None;
        self.chrome_on = None;
        self.apply_safe_area(cx);
        cx.redraw_all();
    }

    /// Continues the page in the system's bars above and below it, also under a scrim.
    fn paint_bars(&mut self) {
        let state = &self.state;
        let covered = state.confirm.is_some()
            || crate::workbench::has_overlay(state)
            || state.picker.is_some()
            || state.questions.is_some()
            || chat_actions::covers_chat(state);
        let page = |role| Bars {
            top: style::page_color(role, covered),
            bottom: style::page_color(role, covered),
            light_ink: style::is_dark(),
        };
        let bars = if state.locked {
            page(style::DESK)
        } else if state.viewer.is_some() {
            Bars {
                top: 0x0B0B0A,
                bottom: 0x0B0B0A,
                light_ink: true,
            }
        } else if state.screen == Screen::Hosts {
            // The first and the last row of the night sky, `resources/orbit.png`.
            Bars {
                top: style::under_scrim(0x020617, covered),
                bottom: style::under_scrim(0x000106, covered),
                light_ink: true,
            }
        } else {
            page(if on_desk(state.screen) {
                style::DESK
            } else {
                style::BG
            })
        };
        if self.bars != Some(bars) {
            self.bars = Some(bars);
            platform::paint_bars(bars);
        }
    }

    pub(super) fn update_shell(&mut self, cx: &mut Cx) {
        self.paint_bars();
        let screen = self.state.screen;
        if self.page.replace(screen) != Some(screen) {
            crate::kit::swipe_row::turn_page(cx);
        }
        let screens = [
            (Screen::Hosts, ids!(screens.hosts)),
            (Screen::Pair, ids!(screens.pair)),
            (Screen::Projects, ids!(screens.projects)),
            (Screen::Threads, ids!(screens.threads)),
            (Screen::Chat, ids!(screens.chat)),
            (Screen::NewThread, ids!(screens.new_thread)),
            (Screen::Files, ids!(screens.files)),
            (Screen::Preview, ids!(screens.preview)),
            (Screen::Scan, ids!(screens.scan)),
            (Screen::Search, ids!(screens.search)),
            (Screen::Archived, ids!(screens.archived)),
            (Screen::Settings, ids!(screens.settings)),
            (Screen::GitLog, ids!(screens.git_log)),
            (Screen::Commit, ids!(screens.commit)),
            (Screen::CommitDiff, ids!(screens.commit_diff)),
            (Screen::Folders, ids!(screens.folders)),
            (Screen::Usage, ids!(screens.usage)),
            (Screen::ThreadUsage, ids!(screens.thread_usage)),
            (Screen::Changes, ids!(screens.changes)),
            (Screen::Overview, ids!(screens.overview)),
            (Screen::Workflows, ids!(screens.workflows)),
            (Screen::Workflow, ids!(screens.workflow)),
            (Screen::NewWorkflow, ids!(screens.new_workflow)),
        ];
        // Someone in the middle of a sentence goes on with it in the conversation that opened.
        if std::mem::take(&mut self.writing_on)
            && screen == Screen::Chat
            && self.ui.prompt_input(ids!(screens.new_thread.prompt)).is_edited(cx)
        {
            self.ui.prompt_input(ids!(screens.chat.prompt)).edit_when_drawn();
        }
        for (editor_screen, path) in [
            (Screen::Chat, ids!(screens.chat.prompt)),
            (Screen::NewThread, ids!(screens.new_thread.prompt)),
        ] {
            if editor_screen != screen {
                self.ui.prompt_input(path).release_editor_focus(cx);
            }
        }
        for (candidate, id) in screens {
            self.ui.widget(id).set_visible(cx, candidate == screen);
        }
        let (title, subtitle) = self.titles();
        let width = self.ui.view(ids!(header)).area().rect(cx).size.x;
        // Beside the title: the bar's padding, and 48 units for each button.
        let available = if width > 0. { width - 136. } else { 260. };
        // The conversation's title opens its menu; the chevron takes room from the title.
        let menu = screen == Screen::Chat
            && self
                .state
                .session()
                .is_some_and(|session| session.thread.is_some());
        self.ui.view(ids!(header.title_mark)).set_visible(cx, menu);
        let available = if menu { available - 21. } else { available };
        let title = crate::text::one_line(&title, crate::text::columns(available, 12.75));
        let subtitle = crate::text::one_line(&subtitle, crate::text::columns(available, 9.));
        // The computers list draws its own top bar, and a computer's tabs have the frame's.
        let tab = self.state.tab();
        self.ui
            .view(ids!(header))
            .set_visible(cx, screen != Screen::Hosts && tab.is_none());
        self.ui.widget(ids!(chrome)).set_visible(cx, tab.is_some());
        let selecting = self.state.work.selection.is_some();
        self.ui.widget(ids!(select_bar)).set_visible(cx, selecting);
        if self.chrome_on != Some(tab.is_some()) {
            self.chrome_on = Some(tab.is_some());
            // The tab starts under the frame's top bar.
            let top = if tab.is_some() {
                crate::screens::chrome::TOP_BAR
            } else {
                0.0
            };
            self.ui
                .view(ids!(screens))
                .apply_over(cx, live! { padding: { top: (top) } });
        }
        style::set_label(cx, &self.ui.label(ids!(header.title)), &title);
        style::set_label(cx, &self.ui.label(ids!(header.subtitle)), &subtitle);
        self.ui
            .label(ids!(header.subtitle))
            .set_visible(cx, !subtitle.is_empty());
        let back = !self.state.back.is_empty();
        self.ui.button(ids!(header.back)).set_visible(cx, back);
        // The usage screens refresh from the right, like Kettu's; the home disconnects there.
        let usage = matches!(screen, Screen::Usage | Screen::ThreadUsage);
        let action = (screen == Screen::Projects && self.state.active.is_some())
            || (usage && self.state.is_ready());
        let button = self.ui.button(ids!(header.action));
        button.set_visible(cx, action);
        let refreshing = usage && self.state.session().is_some_and(Session::refreshing_agents);
        let label = match (usage, refreshing) {
            (true, true) => tr!("刷新中…", "Refreshing…"),
            (true, false) => tr!("刷新", "Refresh"),
            _ => tr!("断开", "Disconnect"),
        };
        style::set_button(cx, &button, label);
        // Taps wait while the host detects; the label says so.
        button.set_enabled(cx, !refreshing);
        // Like Kettu's panel button: a conversation or project opens its files from the right.
        let files = match screen {
            Screen::Chat => self
                .state
                .session()
                .and_then(|session| session.thread.as_ref())
                .and_then(|thread| thread.summary.as_ref())
                .is_some_and(|summary| summary.cwd.is_some()),
            Screen::Threads => self
                .state
                .session()
                .is_some_and(|session| session.list.project.is_some()),
            _ => false,
        };
        self.ui.button(ids!(header.files)).set_visible(cx, files);
        let (search, settings, more) = crate::workbench::header_buttons(&self.state);
        self.ui.button(ids!(header.search)).set_visible(cx, search);
        self.ui
            .button(ids!(header.settings))
            .set_visible(cx, settings);
        self.ui.button(ids!(header.more)).set_visible(cx, more);
        // Keeps the title centred when the right side has no action.
        self.ui.view(ids!(header.balance)).set_visible(
            cx,
            back && !action && !files && !search && !settings && !more,
        );
        self.ui
            .view(ids!(header.rule))
            .set_visible(cx, screen == Screen::Chat);
        // The sheets of these pages start under the bar, whose own scrim goes with theirs.
        let dim = self.state.picker.is_some()
            || self.state.questions.is_some()
            || chat_actions::covers_chat(&self.state);
        self.ui.view(ids!(header.dim)).set_visible(cx, dim);
        let desk = on_desk(screen);
        if self.header_desk != Some(desk) {
            self.header_desk = Some(desk);
            let color = style::rgb(if desk { style::DESK } else { style::BG });
            self.ui
                .view(ids!(header))
                .apply_over(cx, live! { draw_bg: { color: (color) } });
        }

        let toast = self.state.toast.clone();
        self.ui.view(ids!(toast)).set_visible(cx, toast.is_some());
        if let Some(toast) = toast {
            self.ui.label(ids!(toast.text)).set_text(cx, &toast.text);
            if toast.serial != self.toast_serial {
                let (symbol, color) = if toast.error {
                    (live_id!(waiting), style::RED)
                } else if toast.under_way {
                    (live_id!(download), style::BLUE)
                } else {
                    (live_id!(done), style::GREEN)
                };
                style::set_symbol(
                    cx,
                    &self.ui.widget(ids!(toast.mark)),
                    symbol,
                    style::rgb(color),
                );
                if toast.error && self.state.work.prefs.haptics {
                    crate::services::feel(crate::services::Feel::Refused);
                }
                self.toast_serial = toast.serial;
                cx.stop_timer(self.toast_timer);
                self.toast_timer = cx.start_timeout(if toast.error { 6.0 } else { 3.0 });
            }
        }

        let locked = self.state.locked;
        self.ui.view(ids!(lock)).set_visible(cx, locked);
        if locked {
            style::set_label(
                cx,
                &self.ui.label(ids!(lock.title)),
                tr!("Arco 已锁定", "Arco is locked"),
            );
            style::set_label(
                cx,
                &self.ui.label(ids!(lock.note)),
                tr!("验证后继续查看会话", "Unlock to see your conversations"),
            );
            style::set_button(
                cx,
                &self.ui.button(ids!(lock.unlock)),
                tr!("解锁", "Unlock"),
            );
        }
        self.ui
            .widget(ids!(viewer))
            .set_visible(cx, self.state.viewer.is_some());
        let confirm = self.state.confirm.as_ref().map(confirm_text);
        self.ui
            .view(ids!(dialog))
            .set_visible(cx, confirm.is_some());
        if let Some((text, action)) = confirm {
            let (question, text) = split_question(&text);
            for (label, frame, part) in [
                (ids!(dialog.question), ids!(dialog.question_box), question),
                (ids!(dialog.text), ids!(dialog.text_box), text),
            ] {
                style::set_label(cx, &self.ui.label(label), part);
                self.ui.view(frame).set_visible(cx, !part.is_empty());
            }
            style::set_button(cx, &self.ui.button(ids!(dialog.confirm)), action);
            style::set_button(
                cx,
                &self.ui.button(ids!(dialog.cancel)),
                tr!("取消", "Cancel"),
            );
        }
    }

    /// iOS only: keeps the header below the status bar and the composer above the Home
    /// indicator. The pinned Makepad backend draws edge to edge and reports no insets.
    pub(super) fn apply_safe_area(&mut self, cx: &mut Cx) {
        if let Some((top, bottom)) = platform::safe_area_insets() {
            self.ui
                .widget(ids!(main_window.body))
                .apply_over(cx, live! { padding: { top: (top) }, safe_bottom: (bottom) });
        }
    }

    pub(super) fn titles(&self) -> (String, String) {
        let session = self.state.session();
        let relay = self
            .state
            .active
            .as_ref()
            .is_some_and(|active| active.record.relay.is_some());
        let link = session.map(|session| link_text(session.link(), relay));
        let host = self
            .state
            .active
            .as_ref()
            .map_or_else(String::new, |active| active.record.label.clone());
        match self.state.screen {
            Screen::Hosts => ("Arco".to_owned(), String::new()),
            Screen::Pair => (tr!("添加电脑", "Add a computer").to_owned(), String::new()),
            // Like Kettu's home, the page greets with the computer's name itself.
            Screen::Projects => (String::new(), String::new()),
            Screen::Threads => {
                let project = session
                    .and_then(|session| session.list.project.as_deref())
                    .map_or_else(
                        || tr!("全部会话", "All conversations").to_owned(),
                        |path| project_name(path).to_owned(),
                    );
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => host,
                };
                (project, subtitle)
            }
            Screen::Chat => {
                let summary = session
                    .and_then(|session| session.thread.as_ref())
                    .and_then(|thread| thread.summary.as_ref());
                let title = summary
                    .map(|summary| summary.title.trim())
                    .filter(|title| !title.is_empty())
                    .unwrap_or(tr!("会话", "Conversation"))
                    .to_owned();
                // Kettu's subtitle: the project, then the computer.
                let context = summary.map_or_else(String::new, |summary| {
                    let project = summary.cwd.as_deref().map(project_name);
                    [project, Some(host.as_str())]
                        .into_iter()
                        .flatten()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                });
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => context,
                };
                (title, subtitle)
            }
            Screen::NewThread => {
                let project = session
                    .and_then(|session| session.new_thread.cwd.as_deref())
                    .map(project_name)
                    .unwrap_or_default();
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => [host.as_str(), project]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                };
                (tr!("新会话", "New conversation").to_owned(), subtitle)
            }
            Screen::Files => {
                let cwd = session
                    .and_then(|session| session.files.cwd.clone())
                    .unwrap_or_default();
                let dir = session.map_or_else(String::new, |session| session.files.dir.clone());
                let title = if self.state.attach_to.is_some() {
                    tr!("附加文件", "Attach a file")
                } else {
                    tr!("文件与改动", "Files and changes")
                };
                let place = if dir.is_empty() {
                    project_name(&cwd).to_owned()
                } else {
                    format!("{} / {dir}", project_name(&cwd))
                };
                (title.to_owned(), place)
            }
            Screen::Preview => {
                let path = session
                    .and_then(|session| session.files.preview.as_ref())
                    .map_or_else(String::new, |preview| preview.path.clone());
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                (name, tr!("只读预览", "Read-only").to_owned())
            }
            Screen::Scan => (
                tr!("扫描二维码", "Scan the QR code").to_owned(),
                String::new(),
            ),
            Screen::Search
            | Screen::Archived
            | Screen::Settings
            | Screen::GitLog
            | Screen::Commit
            | Screen::CommitDiff
            | Screen::Folders
            | Screen::Usage
            | Screen::Workflows
            | Screen::Workflow
            | Screen::NewWorkflow
            | Screen::ThreadUsage => crate::workbench::titles(&self.state, self.state.screen),
            Screen::Changes => (tr!("变更", "Changes").to_owned(), host),
            Screen::Overview => (tr!("总览", "Overview").to_owned(), host),
        }
    }
}

/// Whether a page is grouped: cards on grey. Pages of code and conversations are plain.
fn on_desk(screen: Screen) -> bool {
    !matches!(screen, Screen::Chat | Screen::Preview | Screen::CommitDiff)
}

/// What the header says about the connection.
pub(super) fn link_text(link: &Link, relay: bool) -> String {
    match link {
        Link::Ready if relay => tr!("已通过中继连接", "Connected through the relay").to_owned(),
        Link::Ready => tr!("已连接", "Connected").to_owned(),
        Link::Connecting { attempt: 0 } => tr!("正在连接…", "Connecting…").to_owned(),
        Link::Connecting { .. } => tr!("正在重新连接…", "Reconnecting…").to_owned(),
        Link::Offline { reason } => trf!("离线：{reason}", "Offline: {reason}"),
        Link::Rejected if relay => tr!(
            "电脑拒绝了这台设备：可能尚未允许、已被撤销或身份已变化。请移除后重新配对。",
            "The computer refused this device: not yet allowed, revoked or changed. Remove it and pair again."
        )
        .to_owned(),
        Link::Rejected => tr!(
            "电脑已移除这台设备，请重新配对。",
            "This device was removed by the host. Pair again."
        )
        .to_owned(),
    }
}

/// The question a dialog starts with, which stands over the rest of its text. A question mark in
/// a quoted name does not end it. Text without a question has none.
fn split_question(text: &str) -> (&str, &str) {
    let mut quoted = false;
    for (at, ch) in text.char_indices() {
        match ch {
            '“' => quoted = true,
            '”' => quoted = false,
            '"' => quoted = !quoted,
            '？' | '?' if !quoted => {
                let (question, rest) = text.split_at(at + ch.len_utf8());
                return (question, rest.trim_start());
            }
            _ => {}
        }
    }
    ("", text)
}

pub(super) fn confirm_text(confirm: &Confirm) -> (String, &'static str) {
    match confirm {
        Confirm::RemoveHost { label, .. } => (
            trf!(
                "移除“{label}”？如果正连着这台电脑，也会在电脑上撤销这台手机；否则之后请在电脑上撤销。",
                "Remove {label}? If the host is connected it also revokes this phone there; otherwise revoke it on the host afterwards."
            ),
            tr!("移除", "Remove"),
        ),
        Confirm::DangerOption { label, .. } => (
            trf!(
                "“{label}”会放宽智能体在电脑上的审批或文件限制。只在你信任的工作中使用。",
                "\"{label}\" relaxes the agent's approval or file safeguards on the host. Use it only for work you trust."
            ),
            tr!("仍要使用", "Use it"),
        ),
        Confirm::SendAsNew { .. } => (
            tr!(
                "电脑无法确认上一次是否收到。再次发送可能会重复，请先查看会话。",
                "The host could not confirm the earlier attempt. Sending again may duplicate it. Check the conversation first."
            )
            .to_owned(),
            tr!("再次发送", "Send again"),
        ),
        Confirm::ForgetSent { .. } => (
            tr!(
                "移除这条消息？它不会再发送，内容也不会保留。",
                "Remove this message? It will not be sent, and its content is not kept."
            )
            .to_owned(),
            tr!("移除", "Remove"),
        ),
        Confirm::Stop {queued:0} => (
            tr!("刚发送的补充消息可能还在排队，停止会清空未送达的消息。仍要停止吗？","A follow-up may still be queued. Stopping may discard it. Stop anyway?").to_owned(),
            tr!("停止","Stop"),
        ),
        Confirm::Stop { queued } => (
            trf!(
                "停止当前回合？队列中的 {queued} 条消息可能会被电脑清空：普通会话在停止时清空队列，托管会话会保留。若想保留其他消息，可以只取消队列里的单条消息。",
                "Stop the current turn? {queued} queued message(s) may be cleared by the host: ordinary conversations clear the queue on Stop, managed ones keep it. Cancel single messages in the queue instead if you want to keep the others."
            ),
            tr!("停止", "Stop"),
        ),
        Confirm::Work(confirm) => crate::workbench::confirm_text(confirm),
        Confirm::Chat(confirm) => chat_actions::confirm_text(confirm),
    }
}

#[cfg(test)]
mod tests {
    use super::split_question;

    #[test]
    fn a_dialog_puts_its_question_over_the_rest() {
        assert_eq!(
            split_question("删除“为什么？”？它会消失。"),
            ("删除“为什么？”？", "它会消失。")
        );
        assert_eq!(
            split_question("Delete \"why?\"? It goes."),
            ("Delete \"why?\"?", "It goes.")
        );
        assert_eq!(
            split_question("“完全访问”会放宽限制。"),
            ("", "“完全访问”会放宽限制。")
        );
    }
}
