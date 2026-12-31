//! End-to-end checks against a real Arco core.
//!
//! The backend is the `websocket` test binary of `arco-core` in its workspace-review fixture
//! mode: the production HTTP server, authentication, pairing, history paging and workspace
//! readers, with an in-process fake agent that streams, asks for approval and stops on request.
//! No agent CLI runs and no quota is spent.
//!
//! Build the fixture at the Arco revision pinned in Cargo.toml.
//!
//! ```text
//! cargo test --locked -p arco-core --test websocket --no-run
//! ARCO_CORE_FIXTURE=<path of the websocket test binary> \
//!   cargo test --locked -p arco-mobile-core --test real_core -- --ignored --nocapture
//! ```

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use arco_mobile_core::{
    hosts::{HostBook, HostRecord, MemorySecrets, SecretStore},
    http,
    net::{self, Connection, Endpoint, NetEvent, Route},
    pairing::{self, HostOrigin, PairFailure, PairRequest},
    proto::{ItemKind, RequestResolution, StopReason},
    random,
    session::{
        ChatPicture, Delivery, Draft, Link, PictureKey, Refusal, SendMode, Session, Target,
        new_thread_key,
    },
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{client_async, tungstenite::Message};

const WAIT: Duration = Duration::from_secs(30);

/// The fixture process. Closing its stdin stops the server.
struct Fixture {
    child: Child,
    stdin: Option<ChildStdin>,
    port: u16,
    token: String,
    _root: tempfile::TempDir,
}

impl Fixture {
    fn start() -> Self {
        let binary = PathBuf::from(std::env::var_os("ARCO_CORE_FIXTURE").expect(
            "set ARCO_CORE_FIXTURE to the arco-core websocket test binary (see the module docs)",
        ));
        let root = tempfile::tempdir().unwrap();
        let mut child = Command::new(binary)
            .arg("--workspace-review-fixture")
            .arg(root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the fixture starts");
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        // The fixture prints again after a sign-in; a closed pipe would crash it.
        std::thread::spawn(move || {
            let mut sink = String::new();
            while stdout.read_line(&mut sink).is_ok_and(|read| read > 0) {
                sink.clear();
            }
        });
        // http://127.0.0.1:<port>/#token=<token>
        let rest = line
            .trim()
            .strip_prefix("http://127.0.0.1:")
            .expect("fixture URL");
        let (port, token) = rest.split_once("/#token=").expect("fixture token");
        Self {
            stdin: child.stdin.take(),
            child,
            port: port.parse().unwrap(),
            token: token.to_owned(),
            _root: root,
        }
    }

    /// The fake agent requires a sign-in before it starts sessions.
    fn sign_in_agent(&mut self) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "complete-sign-in").unwrap();
        stdin.flush().unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                if !std::thread::panicking() {
                    assert!(status.success(), "core fixture failed: {status}");
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The desktop's own local client, used only to switch remote access on and mint pairing codes,
/// as the user would on the host.
struct Desk {
    runtime: tokio::runtime::Runtime,
    socket: tokio_tungstenite::WebSocketStream<TcpStream>,
    next: u64,
}

impl Desk {
    fn connect(fixture: &Fixture) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let port = fixture.port;
        let token = fixture.token.clone();
        let socket = runtime.block_on(async move {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let body = serde_json::to_vec(&json!({ "token": token })).unwrap();
            let authority = format!("127.0.0.1:{port}");
            let response = http::request(
                &mut stream,
                "POST",
                &authority,
                "/api/auth/local",
                None,
                Some(&body),
            )
            .await
            .unwrap();
            assert_eq!(response.status, 200, "local sign-in");
            let session: Value = serde_json::from_slice(&response.body).unwrap();
            let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let (mut socket, _) = client_async(format!("ws://{authority}/api/ws"), stream)
                .await
                .unwrap();
            let hello = json!({"id": 1, "method": "app.hello", "params": {
                "clientName": "desk", "protocolVersion": 1, "session": session["session"]
            }});
            socket
                .send(Message::Text(hello.to_string().into()))
                .await
                .unwrap();
            socket
        });
        let mut desk = Self {
            runtime,
            socket,
            next: 1,
        };
        desk.wait_reply(1).expect("desk hello");
        desk
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        self.next += 1;
        let id = self.next;
        let frame = json!({"id": id, "method": method, "params": params});
        self.runtime
            .block_on(self.socket.send(Message::Text(frame.to_string().into())))
            .unwrap();
        self.wait_reply(id)
    }

    fn wait_reply(&mut self, id: u64) -> Result<Value, Value> {
        self.runtime.block_on(async {
            loop {
                let message = tokio::time::timeout(WAIT, self.socket.next())
                    .await
                    .expect("desk reply in time")
                    .unwrap()
                    .unwrap();
                let Message::Text(text) = message else {
                    continue;
                };
                let frame: Value = serde_json::from_str(text.as_str()).unwrap();
                if frame["id"].as_u64() == Some(id) {
                    return match frame.get("error") {
                        Some(error) => Err(error.clone()),
                        None => Ok(frame["result"].clone()),
                    };
                }
            }
        })
    }

    fn pairing_link(&mut self) -> String {
        let pairing = self.call("remote.createPairing", json!({})).unwrap();
        pairing["url"].as_str().unwrap().to_owned()
    }
}

/// The phone: the production session and connection thread, pumped on the test thread.
struct Phone {
    session: Session,
    connection: Connection,
    events: mpsc::Receiver<NetEvent>,
    sent: Vec<Value>,
}

impl Phone {
    fn connect(endpoint: Endpoint, credential: &str) -> Self {
        let device = pairing::device_id(credential).unwrap().to_owned();
        let (sink, events) = mpsc::channel();
        let route = Route::Direct {
            endpoint,
            session: credential.to_owned(),
        };
        let connection = Connection::start(route, "arco-mobile-test".into(), move |event| {
            let _ = sink.send(event);
        })
        .unwrap();
        Self {
            session: Session::new(&device),
            connection,
            events,
            sent: Vec::new(),
        }
    }

    fn flush(&mut self) {
        for outgoing in self.session.take_outbox() {
            self.sent.push(serde_json::to_value(&outgoing).unwrap());
            assert!(self.connection.request(outgoing));
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Session) -> bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.flush();
            if done(&self.session) {
                return;
            }
            for notice in self.session.take_notices() {
                eprintln!("notice: {:?} {}", notice.kind, notice.text);
            }
            let left = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| {
                    panic!(
                        "timed out waiting for {what}; link {:?}",
                        self.session.link()
                    )
                });
            match self
                .events
                .recv_timeout(left.min(Duration::from_millis(100)))
            {
                Ok(event) => self.session.on_net(event),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => panic!("connection thread stopped"),
            }
        }
    }

    fn sent_params(&self, method: &str) -> Vec<Value> {
        self.sent
            .iter()
            .filter(|frame| frame["method"] == method)
            .map(|frame| frame["params"].clone())
            .collect()
    }
}

fn pair_with(endpoint: &Endpoint, code: &str, proposal: &str) -> Result<String, PairFailure> {
    let request = PairRequest {
        code: code.to_owned(),
        device_name: "Test phone".into(),
        proposed_session: proposal.to_owned(),
    };
    net::pair(endpoint, &request).map(|session| session.session)
}

/// A 1 x 1 transparent PNG.
const PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn items_text(session: &Session) -> Vec<String> {
    let thread = session.thread.as_ref().unwrap();
    thread
        .timeline
        .as_ref()
        .map(|timeline| {
            timeline
                .items()
                .iter()
                .filter_map(|item| match &item.kind {
                    ItemKind::AgentMessage { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn user_messages(session: &Session) -> usize {
    session
        .thread
        .as_ref()
        .and_then(|thread| thread.timeline.as_ref())
        .map_or(0, |timeline| {
            timeline
                .items()
                .iter()
                .filter(|item| matches!(item.kind, ItemKind::UserMessage { .. }))
                .count()
        })
}

fn has_turn_end(session: &Session, reason: StopReason) -> bool {
    session
        .thread
        .as_ref()
        .and_then(|thread| thread.timeline.as_ref())
        .is_some_and(|timeline| {
            timeline.items().iter().any(|item| {
                matches!(&item.kind, ItemKind::TurnEnd { stop_reason, .. } if *stop_reason == reason)
            })
        })
}

fn pending_request(session: &Session) -> Option<String> {
    let thread = session.thread.as_ref()?;
    if thread.loading {
        return None;
    }
    thread
        .timeline
        .as_ref()?
        .pending_requests()
        .next()
        .map(|request| request.request_id.clone())
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn a_paired_phone_drives_a_real_core_over_the_local_network() {
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let status = desk
        .call("remote.set", json!({"enabled": true, "lan": true}))
        .unwrap();
    assert!(
        status["lanUrl"]
            .as_str()
            .unwrap()
            .starts_with("http://127.0.0.1:")
    );

    // Pairing: the link names the origin and the one-time code.
    let link = pairing::parse_link(&desk.pairing_link()).unwrap();
    assert!(link.origin.is_insecure(), "the LAN listener is plain HTTP");
    let endpoint = Endpoint::new(link.origin.clone());
    let code = link.code.clone().unwrap();
    let proposal = random::proposed_session();
    assert_eq!(
        pair_with(&endpoint, "00000000", &random::proposed_session()),
        Err(PairFailure::Rejected)
    );
    let credential = pair_with(&endpoint, &code, &proposal).unwrap();
    assert_eq!(credential, proposal);
    // Repeating the same proposal after a lost answer recovers the same device without a code.
    assert_eq!(
        pair_with(&endpoint, "ffffffff", &proposal).unwrap(),
        proposal
    );
    let secrets = Arc::new(MemorySecrets::default());
    let store = tempfile::tempdir().unwrap();
    let mut book = HostBook::open(store.path()).unwrap();
    let record = HostRecord {
        id: random::hex(8),
        origin: link.origin.clone(),
        relay: None,
        label: "fixture".into(),
        device_name: "Test phone".into(),
        device_id: pairing::device_id(&credential).unwrap().to_owned(),
        paired_at: 1,
        last_connected_at: None,
    };
    book.add(record.clone(), &credential, secrets.as_ref())
        .unwrap();
    assert_eq!(
        secrets.load(&record.id).unwrap().as_deref(),
        Some(credential.as_str())
    );

    // A paired device cannot use desktop-only methods, whatever the client offers.
    let mut phone = Phone::connect(endpoint.clone(), &credential);
    phone.until("hello and lists", |session| {
        session.link() == &Link::Ready && !session.projects.is_empty() && session.list.loaded
    });
    assert!(phone.session.info().unwrap().remote_client);
    // The hello's own round trip is the first latency, with no request of its own.
    assert!(phone.session.latency_ms().is_some());
    let workspace = phone
        .session
        .visible_projects()
        .find(|project| project.name == "workspace")
        .expect("the fixture workspace is a project")
        .path
        .clone();

    // History: newest page first, then older pages against the same snapshot.
    phone.session.show_threads(Some(workspace.clone()));
    phone.until("project threads", |session| {
        session.list.loaded
            && session
                .list
                .threads
                .iter()
                .any(|thread| thread.id == "fake:history")
    });
    phone.session.open_thread("fake:history");
    phone.until("history snapshot", |session| {
        session
            .thread
            .as_ref()
            .is_some_and(|thread| thread.timeline.is_some())
    });
    let first_page = items_text(&phone.session).len();
    assert_eq!(first_page, 100);
    assert!(
        phone
            .session
            .thread
            .as_ref()
            .unwrap()
            .timeline
            .as_ref()
            .unwrap()
            .has_more()
    );
    loop {
        let more = phone
            .session
            .thread
            .as_ref()
            .unwrap()
            .timeline
            .as_ref()
            .unwrap()
            .has_more();
        if !more {
            break;
        }
        let before = items_text(&phone.session).len();
        phone.session.load_older();
        phone.until("an older page", |session| {
            items_text(session).len() > before
        });
    }
    let history = items_text(&phone.session);
    assert_eq!(history.first().map(String::as_str), Some("History item 1"));
    assert!(
        history.len() > 450,
        "all {} history items loaded",
        history.len()
    );
    let timeline = phone
        .session
        .thread
        .as_ref()
        .unwrap()
        .timeline
        .as_ref()
        .unwrap();
    assert!(
        timeline
            .items()
            .iter()
            .zip(timeline.items().iter().skip(1))
            .all(|(older, newer)| older.ordinal < newer.ordinal)
    );
    let snapshot_seqs: Vec<Value> = phone
        .sent_params("threads.items")
        .iter()
        .map(|params| params["snapshotSeq"].clone())
        .collect();
    assert!(snapshot_seqs.windows(2).all(|pair| pair[0] == pair[1]));
    phone.session.close_thread();

    // Read-only workspace: listing, Git status, one file's diff and a text preview.
    phone.session.browse(&workspace, "");
    phone.until("workspace listing and status", |session| {
        !session.files.loading && session.files.status.is_some()
    });
    let names: Vec<String> = phone
        .session
        .files
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    assert!(
        names.contains(&"README.md".into()) && names.contains(&"nested".into()),
        "{names:?}"
    );
    let status = phone.session.files.status.clone().unwrap();
    assert!(status.is_repo && status.dirty);
    assert!(
        status
            .files
            .iter()
            .any(|file| file.path == "sub/deep/changed.rs")
    );
    phone.session.preview_diff("sub/deep/changed.rs");
    phone.until("a diff", |session| {
        session
            .files
            .preview
            .as_ref()
            .is_some_and(|preview| !preview.loading)
    });
    let diff = phone
        .session
        .files
        .preview
        .as_ref()
        .unwrap()
        .diff
        .clone()
        .unwrap();
    let unified = diff.diff.unwrap_or_default();
    assert!(
        unified.contains("-fn old() {}") && unified.contains("+fn new() {}"),
        "{unified}"
    );
    phone.session.preview_file("README.md");
    phone.until("a file preview", |session| {
        session
            .files
            .preview
            .as_ref()
            .is_some_and(|preview| !preview.loading)
    });
    let preview = phone.session.files.preview.clone().unwrap();
    assert!(format!("{:?}", preview.file.unwrap().content).contains("# Heading"));
    phone.session.preview_file("../outside.txt");
    phone.until("a refused path", |session| {
        session
            .files
            .preview
            .as_ref()
            .is_some_and(|preview| !preview.loading)
    });
    assert!(
        phone
            .session
            .files
            .preview
            .as_ref()
            .unwrap()
            .error
            .is_some()
    );

    // A new conversation streams, asks for approval and finishes once approved.
    fixture.sign_in_agent();
    phone.session.refresh();
    phone.until("signed-in agent", |session| {
        session.agents.iter().any(|agent| agent.id == "fake")
    });
    phone.session.begin_new_thread(&workspace);
    phone.until("agent options", |session| {
        session.new_thread.agent_id.as_deref() == Some("fake") && !session.new_thread.loading
    });
    let key = new_thread_key(&workspace);
    phone.session.set_draft_text(&key, "Hello from the phone");
    phone.session.start_thread().unwrap();
    phone.until("the started thread", |session| {
        session.draft(&key).is_none()
    });
    let started = phone.session.take_started().expect("a started thread");
    assert_eq!(started.key, key);
    // Still on the form that started it, the phone opens the new conversation.
    phone.session.open_started(&started);
    let started = started.thread_id;
    phone.until("an approval request", |session| {
        pending_request(session).is_some()
    });
    assert!(
        items_text(&phone.session)
            .iter()
            .any(|text| text.starts_with("Fake "))
    );
    let request_id = pending_request(&phone.session).unwrap();
    assert_eq!(
        phone.session.respond(
            &request_id,
            RequestResolution::Selected {
                option_id: "rm".into()
            }
        ),
        Err(arco_mobile_core::session::Refusal::UnknownOption)
    );
    phone
        .session
        .respond(
            &request_id,
            RequestResolution::Selected {
                option_id: "allow".into(),
            },
        )
        .unwrap();
    phone.until("the finished turn", |session| {
        pending_request(session).is_none() && has_turn_end(session, StopReason::EndTurn)
    });
    assert!(items_text(&phone.session).contains(&"Fake stream".to_owned()));

    // Model options change through the host and stick.
    phone.session.set_option("model", "chosen", false).unwrap();
    phone.until("the new model", |session| {
        session.thread.as_ref().is_some_and(|thread| {
            thread.option_change.is_none()
                && thread
                    .options
                    .iter()
                    .any(|option| option.id == "model" && option.current_value == "chosen")
        })
    });

    // A follow-up that waits for approval can be stopped.
    phone
        .session
        .set_draft_text(&started, "Request approval before stop");
    // The fake agent takes images, so a phone image goes along as an `image` block.
    phone
        .session
        .attach_image(&started, "image/png", PIXEL_PNG)
        .unwrap();
    phone.session.send().unwrap();
    phone.until("the confirmed send", |session| {
        session.draft(&started).is_none()
    });
    phone.until("the image in the timeline", |session| {
        session
            .thread
            .as_ref()
            .and_then(|thread| thread.timeline.as_ref())
            .is_some_and(|timeline| {
                timeline.items().iter().any(|item| {
                    matches!(&item.kind, ItemKind::UserMessage { content, from: None }
                        if content.iter().any(|block| matches!(block,
                            arco_mobile_core::proto::ContentBlock::Image { mime_type, .. } if mime_type == "image/png")))
                })
            })
    });
    phone.until("a second approval request", |session| {
        pending_request(session).is_some()
    });
    // A follow-up remains cancellable while approval is pending.
    phone.session.refresh();
    phone.until("active list", |s| s.active.iter().any(|t| t.id == started));
    phone.session.set_draft_text(&started, "Wait for this turn");
    phone.session.send_as(SendMode::Queue).unwrap();
    phone.until("queued follow-up", |s| {
        s.draft(&started).is_none() && s.thread.as_ref().is_some_and(|t| !t.queue.is_empty())
    });
    let queue_id = phone.session.thread.as_ref().unwrap().queue[0].id.clone();
    phone.session.cancel_queued(&queue_id).unwrap();
    phone.until("queue cancellation", |s| {
        s.thread.as_ref().is_some_and(|t| t.queue.is_empty())
    });
    phone.session.interrupt().unwrap();
    phone.until("the stopped turn", |session| {
        has_turn_end(session, StopReason::Cancelled)
    });
    let receipt = phone.sent_params("threads.send")[0]["clientMessageId"]
        .as_str()
        .unwrap()
        .to_owned();
    let messages_before = user_messages(&phone.session);
    assert_eq!(messages_before, 2);

    // After a lost answer the phone only asks for the receipt; it never sends again.
    let mut restarted = Phone::connect(endpoint.clone(), &credential);
    let attempt = |id: &str| Draft {
        attempt: Some(arco_mobile_core::session::Attempt {
            client_message_id: id.into(),
            text: "Request approval before stop".into(),
            files: Vec::new(),
            inserted: Vec::new(),
            images: Vec::new(),
            target: Target::Send {
                thread_id: started.clone(),
            },
            delivery: Delivery::Unconfirmed,
        }),
        ..Draft::default()
    };
    restarted.session.import_drafts(BTreeMap::from([
        (started.clone(), attempt(&receipt)),
        ("other".to_owned(), {
            let mut draft = attempt("never-sent-receipt");
            if let Some(attempt) = draft.attempt.as_mut() {
                attempt.target = Target::Send {
                    thread_id: started.clone(),
                };
            }
            draft
        }),
    ]));
    restarted.until("receipt checks", |session| {
        session.link() == &Link::Ready
            && session.draft(&started).is_none()
            && session
                .draft("other")
                .and_then(|draft| draft.attempt.as_ref())
                .is_some_and(|attempt| attempt.delivery == Delivery::Unknown)
    });
    let sends = restarted.sent_params("threads.send");
    assert_eq!(sends.len(), 2);
    assert!(sends.iter().all(|params| params["recoverOnly"] == true));
    restarted.session.open_thread(&started);
    restarted.until("the thread after recovery", |session| {
        session
            .thread
            .as_ref()
            .is_some_and(|thread| thread.timeline.is_some())
    });
    assert_eq!(
        user_messages(&restarted.session),
        messages_before,
        "nothing was resent"
    );
    // The desktop starts the turn. The paired phone promotes one queued message
    // into that same turn, then steers it directly without replaying either send.
    desk.call(
        "threads.send",
        json!({"threadId":started,"content":[{"type":"text","text":"Start on desktop"}]}),
    )
    .unwrap();
    restarted.until("running desktop turn", |s| {
        s.thread.as_ref().is_some_and(|t| t.is_active()) && user_messages(s) == messages_before + 1
    });
    restarted.session.set_draft_text(&started, "Promote this");
    restarted.session.send_as(SendMode::Queue).unwrap();
    restarted.until("queued from phone", |s| {
        s.draft(&started).is_none() && s.thread.as_ref().is_some_and(|t| t.queue.len() == 1)
    });
    let queued = restarted.session.thread.as_ref().unwrap().queue[0]
        .id
        .clone();
    restarted.session.steer_queued(&queued).unwrap();
    restarted.until("delivered into desktop turn", |s| {
        s.thread.as_ref().is_some_and(|t| t.queue.is_empty())
            && user_messages(s) == messages_before + 2
    });
    restarted
        .session
        .set_draft_text(&started, "Finish queue fixture turn");
    restarted.session.send_as(SendMode::Steer).unwrap();
    restarted.until("steered by phone", |s| {
        s.draft(&started).is_none()
            && user_messages(s) == messages_before + 3
            && s.thread.as_ref().is_some_and(|t| !t.is_active())
    });
    desk.call(
        "threads.send",
        json!({"threadId":started,"content":[{"type":"text","text":"Stop this desktop turn"}]}),
    )
    .unwrap();
    restarted.until("another desktop turn", |s| {
        s.thread.as_ref().is_some_and(|t| t.is_active()) && user_messages(s) == messages_before + 4
    });
    restarted.session.interrupt().unwrap();
    restarted.until("phone interrupted desktop", |s| {
        s.thread
            .as_ref()
            .is_some_and(|t| !t.is_active() && !t.interrupting())
    });
    restarted.connection.shutdown();

    // A paired device cannot mint pairing codes or change remote access.
    let mut intruder = Desk::connect_paired(&link.origin, &credential);
    let refused = intruder
        .call("remote.createPairing", json!({}))
        .unwrap_err();
    assert_eq!(refused["code"], "unauthorized");

    // Revoking the device ends the session; the stored credential is then dropped.
    phone.session.revoke().unwrap();
    phone.until("the revoked pairing", Session::is_revoked);
    phone.until("the rejected credential", |session| {
        session.link() == &Link::Rejected
    });
    book.remove(&record.id, secrets.as_ref()).unwrap();
    assert_eq!(secrets.load(&record.id).unwrap(), None);
    assert!(book.hosts().is_empty());
}

impl Desk {
    /// A raw client using a paired credential, to probe what the host refuses.
    fn connect_paired(origin: &HostOrigin, credential: &str) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let authority = origin.authority();
        let url = origin.ws_url();
        let credential = credential.to_owned();
        let socket = runtime.block_on(async move {
            let stream = TcpStream::connect(authority.as_str()).await.unwrap();
            let (mut socket, _) = client_async(url, stream).await.unwrap();
            let hello = json!({"id": 1, "method": "app.hello", "params": {
                "clientName": "probe", "protocolVersion": 1, "session": credential
            }});
            socket
                .send(Message::Text(hello.to_string().into()))
                .await
                .unwrap();
            socket
        });
        let mut desk = Self {
            runtime,
            socket,
            next: 1,
        };
        desk.wait_reply(1).expect("paired hello");
        desk
    }
}

/// A TLS front for the core's loopback port, standing in for Tailscale Serve or a reverse proxy.
fn tls_proxy(target: u16) -> (SocketAddr, rustls::RootCertStore) {
    use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

    let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca_params, KeyPair::generate().unwrap()).unwrap();
    let leaf_key = KeyPair::generate().unwrap();
    let leaf = CertificateParams::new(vec!["arco.example.test".to_owned()])
        .unwrap()
        .signed_by(&leaf_key, &ca)
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(ca.as_ref().der().to_vec()))
        .unwrap();
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(leaf.der().to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let (ready, address) = mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            ready.send(listener.local_addr().unwrap()).unwrap();
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    return;
                };
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut client) = acceptor.accept(client).await else {
                        return;
                    };
                    let Ok(mut upstream) = TcpStream::connect(("127.0.0.1", target)).await else {
                        return;
                    };
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                });
            }
        });
    });
    (address.recv().unwrap(), roots)
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn pairing_over_https_verifies_the_certificate_and_reaches_the_core() {
    let fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let (proxy, roots) = tls_proxy(fixture.port);
    let origin = format!("https://arco.example.test:{}", proxy.port());
    desk.call(
        "remote.set",
        json!({"enabled": true, "externalUrl": origin}),
    )
    .unwrap();
    let link = pairing::parse_link(&desk.pairing_link()).unwrap();
    assert_eq!(link.origin, HostOrigin::parse(&origin).unwrap());
    let code = link.code.unwrap();

    // The Mozilla roots do not include the test CA, so the phone refuses the host.
    let mut untrusted = Endpoint::new(link.origin.clone());
    untrusted.connect_to = Some(proxy);
    let failure = pair_with(&untrusted, &code, &random::proposed_session()).unwrap_err();
    assert!(
        matches!(&failure, PairFailure::Network(reason) if reason.to_ascii_lowercase().contains("certificate")),
        "{failure:?}"
    );

    let mut trusted = untrusted.clone();
    trusted.tls = Arc::new(net::tls_with_roots(roots));
    let credential = pair_with(&trusted, &code, &random::proposed_session()).unwrap();
    let mut phone = Phone::connect(trusted, &credential);
    phone.until("hello over TLS", |session| {
        session.link() == &Link::Ready && !session.projects.is_empty()
    });
    assert!(phone.session.info().unwrap().remote_client);
    phone.connection.shutdown();
}

/// A phone paired over the LAN listener and connected, with the fixture's agent signed in.
fn paired_phone(fixture: &mut Fixture, desk: &mut Desk) -> (Phone, HostOrigin, String) {
    desk.call("remote.set", json!({"enabled": true, "lan": true}))
        .unwrap();
    let link = pairing::parse_link(&desk.pairing_link()).unwrap();
    let endpoint = Endpoint::new(link.origin.clone());
    let credential = pair_with(
        &endpoint,
        &link.code.clone().unwrap(),
        &random::proposed_session(),
    )
    .unwrap();
    fixture.sign_in_agent();
    let mut phone = Phone::connect(endpoint, &credential);
    phone.until("hello, lists and the agent", |session| {
        session.link() == &Link::Ready
            && !session.projects.is_empty()
            && session.list.loaded
            && session.agents.iter().any(|agent| agent.id == "fake")
    });
    (phone, link.origin, credential)
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn a_project_file_link_downloads_the_original_bytes() {
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let (mut phone, _, _) = paired_phone(&mut fixture, &mut desk);
    phone.session.open_thread("fake:history");
    phone.until("history", |s| {
        s.thread.as_ref().is_some_and(|t| t.timeline.is_some())
    });
    let thread = phone.session.thread.as_ref().unwrap();
    let cwd = thread.summary.as_ref().unwrap().cwd.clone().unwrap();
    let assets = tempfile::tempdir_in(&cwd).unwrap();
    let dest = tempfile::tempdir().unwrap();
    let source = assets.path().join("demo clip.mp4");
    let bytes = vec![0x81; 3 * 1024 * 1024 + 7];
    std::fs::write(&source, &bytes).unwrap();
    let href = source.to_string_lossy().replace('\\', "/").replace(' ', "%20");
    let path = arco_mobile_core::media::file_path(&cwd, &href).unwrap();
    phone.session.download_file(&cwd, &path, dest.path()).unwrap();
    phone.until("file download", |s| s.download.is_none());
    let result = phone.session.take_downloaded().unwrap().unwrap();
    assert_eq!(result, dest.path().join("demo clip.mp4"));
    assert!(std::fs::read(result).unwrap() == bytes);
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn project_picture_round_trips_over_the_phone_connection() {
    use arco_mobile_core::media;
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let (mut phone, _, _) = paired_phone(&mut fixture, &mut desk);
    phone.session.open_thread("fake:history");
    phone.until("history snapshot", |s| {
        s.thread.as_ref().is_some_and(|t| t.timeline.is_some())
    });
    let cwd = phone
        .session
        .thread
        .as_ref()
        .unwrap()
        .summary
        .as_ref()
        .unwrap()
        .cwd
        .clone()
        .unwrap();
    let assets = tempfile::Builder::new().prefix("build-").tempdir_in(&cwd).unwrap();
    let file = assets.path().join("share/chart.png");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let bytes = picture_png(900, 600);
    std::fs::write(&file, &bytes).unwrap();
    let path = media::image_path(&cwd, &file.to_string_lossy().replace('\\', "/")).unwrap();
    let key = PictureKey::Project(path);
    phone
        .session
        .load_pictures("fake:history", Some(&cwd), std::slice::from_ref(&key));
    phone.until("project picture", |s| {
        !matches!(
            s.thread.as_ref().unwrap().picture(&key),
            Some(ChatPicture::Loading)
        )
    });
    let Some(ChatPicture::Ready {
        data,
        reduced: true,
        ..
    }) = phone.session.thread.as_ref().unwrap().picture(&key)
    else {
        panic!("project picture unavailable");
    };
    let copy = media::decode(data).unwrap();
    assert!(copy.starts_with(b"\xff\xd8\xff"));
    assert!(copy.len() * 20 < bytes.len(), "{} bytes", copy.len());
    assert!(phone.session.files.preview.is_none());
}

/// A picture without compression, as a PNG.
fn picture_png(width: u32, height: u32) -> Vec<u8> {
    let mut rows = Vec::new();
    for y in 0..height {
        rows.push(0);
        rows.extend((0..width).flat_map(|x| [(x ^ y) as u8, x as u8, y as u8]));
    }
    let mut data = vec![0x78, 0x01];
    let blocks = rows.chunks(65_535);
    let last = blocks.len() - 1;
    for (at, block) in blocks.enumerate() {
        let len = block.len() as u16;
        data.push(u8::from(at == last));
        data.extend(len.to_le_bytes());
        data.extend((!len).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = rows.iter().fold((1, 0), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    let mut header = [width.to_be_bytes(), height.to_be_bytes()].concat();
    header.extend([8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
        png.extend((data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend(kind);
        png.extend(data);
        let crc = png[start..].iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
            })
        });
        png.extend((!crc).to_be_bytes());
    }
    png
}

/// The first message of the open conversation with an image that its page left out.
fn left_out_image(session: &Session) -> Option<PictureKey> {
    use arco_mobile_core::media;
    let timeline = session.thread.as_ref()?.timeline.as_ref()?;
    let item = timeline
        .items()
        .iter()
        .find(|item| media::left_out_image(item, 0).is_some())?;
    Some(PictureKey::Item {
        item_id: item.id.clone(),
        index: 0,
    })
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn an_image_in_a_message_is_read_in_the_size_it_is_shown() {
    use arco_mobile_core::media;
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let (mut phone, _, _) = paired_phone(&mut fixture, &mut desk);
    let workspace = phone
        .session
        .visible_projects()
        .find(|project| project.name == "workspace")
        .unwrap()
        .path
        .clone();
    let original = picture_png(900, 600);
    let draft = new_thread_key(&workspace);
    phone
        .session
        .attach_image(&draft, "image/png", &original)
        .unwrap();
    let thread = finished_conversation(&mut phone, &workspace, "Look at a picture");
    let open = |phone: &mut Phone| {
        phone.session.open_thread(&thread);
        phone.session.reopen_thread();
        phone.until("the conversation", |session| {
            session
                .thread
                .as_ref()
                .is_some_and(|thread| thread.writable())
        });
    };
    open(&mut phone);
    let key = left_out_image(&phone.session).expect("the page leaves the image out");
    let load = |phone: &mut Phone| {
        phone
            .session
            .load_pictures(&thread, Some(&workspace), std::slice::from_ref(&key));
    };
    let data = |picture: Option<&ChatPicture>| match picture {
        Some(ChatPicture::Ready { data, reduced, .. }) => Some((data.clone(), *reduced)),
        _ => None,
    };
    load(&mut phone);
    phone.until("its small copy", |session| {
        data(session.thread.as_ref().unwrap().picture(&key)).is_some()
    });
    let (copy, reduced) = data(phone.session.thread.as_ref().unwrap().picture(&key)).unwrap();
    assert!(reduced);
    assert!(copy.len() * 20 < original.len(), "{} bytes", copy.len());
    assert!(media::decode(&copy).unwrap().starts_with(b"\xff\xd8\xff"));

    phone.session.view_picture(key.clone());
    phone.until("the picture in full", |session| {
        let viewed = session.thread.as_ref().unwrap().viewed_picture(&key);
        data(viewed).is_some_and(|(whole, _)| whole.len() > copy.len())
    });
    phone.session.close_picture();
    let edges: Vec<_> = phone
        .sent_params("threads.readImage")
        .iter()
        .map(|params| params["edge"].clone())
        .collect();
    assert_eq!(edges, [json!(media::THUMB_SIDE), json!(media::FULL_SIDE)]);

    // A reload keeps the copy, so nothing is read again.
    open(&mut phone);
    assert_eq!(left_out_image(&phone.session).as_ref(), Some(&key));
    assert!(!phone.session.wants_pictures(std::slice::from_ref(&key)));

    // The event that brings a message leaves its image out as well.
    phone
        .session
        .attach_image(&thread, "image/png", &original)
        .unwrap();
    phone
        .session
        .set_draft_text(&thread, "Finish queue fixture turn");
    phone.session.send().unwrap();
    phone.until("the second message", |session| {
        let thread = session.thread.as_ref().unwrap();
        let items = thread.timeline.as_ref().unwrap().items();
        let left_out = |item: &&_| media::left_out_image(item, 0).is_some();
        items.iter().filter(left_out).count() == 2 && !thread.is_active()
    });

    // An edit from the message reads the original first. This host then refuses it while the agent's
    // background work runs: both messages stay and nothing comes back into the composer.
    let PictureKey::Item { item_id, .. } = &key else {
        unreachable!()
    };
    let edit = phone.session.ask_edit(item_id).unwrap();
    phone.session.edit_from(&edit).unwrap();
    phone.until("the refused edit", |session| {
        !session.thread.as_ref().unwrap().ops.rolling_back
    });
    assert_eq!(phone.sent_params("threads.readImage").len(), 3);
    assert_eq!(phone.sent_params("threads.rollback").len(), 1);
    let draft = phone.session.draft(&thread);
    assert!(draft.is_none_or(|draft| draft.text.is_empty() && draft.images.is_empty()));
    let items = phone.session.thread.as_ref().unwrap();
    let items = items.timeline.as_ref().unwrap().items();
    let kept = |item: &&_| media::left_out_image(item, 0).is_some();
    assert_eq!(items.iter().filter(kept).count(), 2);
}

/// Starts a conversation with `text` and what the draft has, approves the fake agent's request and
/// waits for the turn to end, so the conversation is idle. Returns its ID.
fn finished_conversation(phone: &mut Phone, workspace: &str, text: &str) -> String {
    phone.session.begin_new_thread(workspace);
    phone.until("agent options", |session| {
        session.new_thread.agent_id.as_deref() == Some("fake") && !session.new_thread.loading
    });
    let key = new_thread_key(workspace);
    phone.session.set_draft_text(&key, text);
    phone.session.start_thread().unwrap();
    phone.until("the started thread", |session| session.draft(&key).is_none());
    let started = phone.session.take_started().expect("a started thread");
    phone.session.open_started(&started);
    phone.until("an approval request", |session| {
        pending_request(session).is_some()
    });
    let request_id = pending_request(&phone.session).unwrap();
    phone
        .session
        .respond(
            &request_id,
            RequestResolution::Selected {
                option_id: "allow".into(),
            },
        )
        .unwrap();
    phone.until("the finished turn", |session| {
        has_turn_end(session, StopReason::EndTurn)
            && session.thread.as_ref().is_some_and(|thread| !thread.is_active())
    });
    phone.session.close_thread();
    started.thread_id
}

#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn a_paired_phone_searches_manages_and_reads_git_history() {
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    let (mut phone, origin, credential) = paired_phone(&mut fixture, &mut desk);
    let workspace = phone
        .session
        .visible_projects()
        .find(|project| project.name == "workspace")
        .expect("the fixture workspace is a project")
        .path
        .clone();
    let thread = finished_conversation(&mut phone, &workspace, "Parser cleanup from the phone");

    // Usage: the conversation brings the tokens of its last turn, and the host detects its
    // agents again on request, with their rate limits.
    phone.session.open_thread(&thread);
    phone.until("the conversation's usage", |session| {
        session.thread.as_ref().is_some_and(|open| !open.loading)
    });
    let usage = &phone.session.thread.as_ref().unwrap().usage;
    let last = usage.last_turn.as_ref().expect("the last turn's tokens");
    assert_eq!((last.input, last.output), (Some(12), Some(7)));
    phone.session.close_thread();
    phone.session.refresh_agents().unwrap();
    phone.until("the refreshed agents", |session| {
        !session.refreshing_agents()
    });
    assert_eq!(phone.sent_params("agents.refresh"), [json!({})]);
    let fake = phone
        .session
        .agents
        .iter()
        .find(|agent| agent.id == "fake")
        .expect("the fake agent after the refresh");
    let labels: Vec<_> = fake
        .rate_limits
        .iter()
        .map(|limit| limit.label.as_str())
        .collect();
    assert_eq!(labels, ["five_hour", "weekly"]);

    // Search finds it by a word of its first message, as the user types.
    phone.session.search_threads("Parser", None);
    phone.until("a search hit", |session| {
        let search = &session.workbench.search;
        !search.loading && search.hits.iter().any(|hit| hit.thread.id == thread)
    });
    assert_eq!(phone.sent_params("search.threads")[0]["interactive"], true);
    phone.session.search_threads("Parser", Some("/nowhere".into()));
    phone.until("the narrowed search", |session| !session.workbench.search.loading);
    assert_eq!(phone.session.workbench.search.shown().count(), 0);

    // Rename, pin, archive, restore and delete, each confirmed by the host.
    phone.session.rename_thread(&thread, "Renamed on the phone").unwrap();
    // The list event may come before the answer; the next change waits for the answer.
    phone.until("the new title", |session| {
        session.workbench.changing.is_empty()
            && session
                .find_summary(&thread)
            .is_some_and(|summary| summary.title == "Renamed on the phone")
    });
    phone.session.pin_thread(&thread, true).unwrap();
    phone.until("the pin", |session| {
        session.workbench.changing.is_empty()
            && session.find_summary(&thread).is_some_and(|summary| summary.pinned)
    });
    phone.session.pin_thread(&thread, false).unwrap();
    phone.until("no pin", |session| {
        session.workbench.changing.is_empty()
            && session.find_summary(&thread).is_some_and(|summary| !summary.pinned)
    });
    phone.session.archive_thread(&thread, true).unwrap();
    phone.until("the archive", |session| {
        session.workbench.changing.is_empty() && session.recent.iter().all(|t| t.id != thread)
    });
    phone.session.show_archived(Some(workspace.clone()));
    phone.until("the archived list", |session| {
        let archived = &session.workbench.archived;
        archived.loaded && !archived.loading
    });
    assert!(
        phone
            .session
            .workbench
            .archived
            .threads
            .iter()
            .any(|t| t.id == thread)
    );
    phone.session.archive_thread(&thread, false).unwrap();
    phone.until("the restored conversation", |session| {
        session.workbench.changing.is_empty()
            && session.workbench.archived.threads.is_empty()
            && session.recent.iter().any(|t| t.id == thread)
    });
    // The same word finds it, by its new title, and a control conversation before the deletion,
    // and only the control after it.
    let control = finished_conversation(&mut phone, &workspace, "Renamed notes kept as control");
    phone.session.end_search();
    phone.session.search_threads("Renamed", None);
    phone.until("the search before deleting", |session| {
        !session.workbench.search.loading
    });
    let search = &phone.session.workbench.search;
    assert!(search.error.is_none(), "{:?}", search.error);
    assert!(search.hits.iter().any(|hit| hit.thread.id == thread));
    assert!(search.hits.iter().any(|hit| hit.thread.id == control));
    phone.session.delete_thread(&thread).unwrap();
    phone.until("the deletion", |session| {
        session.workbench.changing.is_empty()
            && session.find_summary(&thread).is_none()
    });
    phone.session.end_search();
    phone.session.search_threads("Renamed", None);
    phone.until("the search after deleting", |session| {
        !session.workbench.search.loading
    });
    let search = &phone.session.workbench.search;
    assert!(search.error.is_none(), "{:?}", search.error);
    assert!(
        search.hits.iter().all(|hit| hit.thread.id != thread),
        "a deleted conversation leaves search"
    );
    assert!(search.hits.iter().any(|hit| hit.thread.id == control));

    // Projects: renamed, pinned, hidden and shown again; their idle conversations archived.
    phone.session.rename_project(&workspace, "Fixture").unwrap();
    phone.until("the project name", |session| {
        session.workbench.changing_projects.is_empty()
            && session
                .projects
            .iter()
            .any(|project| project.path == workspace && project.name == "Fixture")
    });
    phone.session.pin_project(&workspace, true).unwrap();
    phone.until("the pinned project", |session| {
        session.workbench.changing_projects.is_empty()
            && session
                .projects
                .iter()
                .any(|project| project.path == workspace && project.pinned)
    });
    // Read from the host again, the project stays pinned.
    phone.session.refresh();
    phone.until("the project list read again", |session| {
        session.pending_requests() == 0
    });
    assert!(
        phone
            .session
            .projects
            .iter()
            .any(|project| project.path == workspace && project.pinned)
    );
    phone.session.hide_project(&workspace, true).unwrap();
    phone.until("the hidden project", |session| {
        session.workbench.changing_projects.is_empty()
            && session.visible_projects().all(|project| project.path != workspace)
    });
    phone.session.hide_project(&workspace, false).unwrap();
    phone.until("the shown project", |session| {
        session.workbench.changing_projects.is_empty()
            && session.visible_projects().any(|project| project.path == workspace)
    });
    // Archiving a project's idle conversations keeps one whose agent is still attached.
    let other = finished_conversation(&mut phone, &workspace, "Second conversation");
    phone.session.archive_project_threads(&workspace).unwrap();
    phone.until("the archived project", |session| {
        session.workbench.changing_projects.is_empty()
    });
    assert!(phone.session.recent.iter().any(|t| t.id == other));
    phone.session.show_archived(Some(workspace.clone()));
    phone.until("the project's archived list", |session| {
        let archived = &session.workbench.archived;
        archived.loaded && !archived.loading
    });
    let archived = &phone.session.workbench.archived.threads;
    assert!(!archived.is_empty());
    assert!(archived.iter().all(|t| t.archived && t.id != thread));

    // Folders inside the project, its worktrees, and nothing above the project's root.
    phone.session.open_folders(&workspace);
    phone.until("the project's folders", |session| {
        let folders = &session.workbench.folders;
        folders.listing.is_some() && folders.worktrees.is_some() && !folders.loading
    });
    let folders = &phone.session.workbench.folders;
    let names: Vec<_> = folders.folders().map(|entry| entry.name.clone()).collect();
    assert!(names.contains(&"nested".to_owned()) && names.contains(&"sub".to_owned()));
    assert!(folders.listing.as_ref().unwrap().parent.is_none());
    let worktrees = folders.worktrees.as_ref().unwrap();
    assert!(worktrees.is_repo && worktrees.worktrees.iter().any(|w| w.is_main));
    let sub = folders
        .folders()
        .find(|entry| entry.name == "sub")
        .unwrap()
        .path
        .clone();
    phone.session.browse_folders(&sub);
    phone.until("a subfolder", |session| {
        session
            .workbench
            .folders
            .listing
            .as_ref()
            .is_some_and(|listing| listing.path == sub)
    });
    assert!(
        phone
            .session
            .workbench
            .folders
            .listing
            .as_ref()
            .unwrap()
            .parent
            .is_some()
    );
    let home = phone.session.info().unwrap().home_dir.clone();
    phone.session.browse_folders(&home);
    phone.until("the refused folder", |session| {
        session.workbench.folders.error.is_some()
    });

    // A worktree beside the repository is listed, but outside every project the host refuses
    // it, as it refuses to start a conversation there, until the computer adds it as a project.
    fn worktree(repository: &str, args: &[&str], path: &std::path::Path) -> std::process::Output {
        Command::new("git")
            .current_dir(repository)
            .args(["-c", "core.autocrlf=false", "worktree"])
            .args(args)
            .arg(path)
            .output()
            .unwrap()
    }
    /// Removes the worktree again, also after a failure: the fixture compares its files when it
    /// stops.
    struct Sibling<'a>(&'a str, PathBuf);
    impl Drop for Sibling<'_> {
        fn drop(&mut self) {
            let _ = worktree(self.0, &["remove", "--force"], &self.1);
        }
    }
    let sibling = Sibling(
        &workspace,
        PathBuf::from(&workspace).with_file_name("feature"),
    );
    let added = worktree(&workspace, &["add", "-q", "--detach"], &sibling.1);
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    phone.session.open_folders(&workspace);
    phone.until("the worktree beside the project", |session| {
        let folders = &session.workbench.folders;
        !folders.loading
            && folders.listing.is_some()
            && folders
                .worktrees
                .as_ref()
                .is_some_and(|worktrees| worktrees.worktrees.len() == 2)
    });
    let folders = &phone.session.workbench.folders;
    let here = folders.listing.as_ref().unwrap().path.clone();
    let feature = folders.worktrees.as_ref().unwrap().worktrees[1]
        .path
        .clone();
    phone.session.browse_folders(&feature);
    phone.until("the refused worktree", |session| {
        session.workbench.folders.error.is_some()
    });
    let folders = &phone.session.workbench.folders;
    assert!(
        folders.error.as_deref().unwrap().contains("添加为项目"),
        "{:?}",
        folders.error
    );
    assert_eq!(folders.listing.as_ref().unwrap().path, here);
    desk.call("projects.add", json!({"path": feature})).unwrap();
    phone.session.browse_folders(&feature);
    phone.until("the worktree added as a project", |session| {
        let folders = &session.workbench.folders;
        folders.error.is_none()
            && folders
                .listing
                .as_ref()
                .is_some_and(|listing| listing.path == feature)
    });
    desk.call("projects.remove", json!({"path": feature}))
        .unwrap();
    drop(sibling);

    // Git history: the fixture's commit, its files and one file's changes, and blame.
    phone.session.open_git(&workspace);
    phone.until("the history and branches", |session| {
        let git = &session.workbench.git;
        !git.log.loading && !git.log.commits.is_empty() && git.branches.result.is_some()
    });
    let git = &phone.session.workbench.git;
    assert_eq!(git.log.commits[0].subject, "Review fixture");
    assert!(git.branches.result.as_ref().unwrap().is_repo);
    let id = git.log.commits[0].id.clone();
    phone.session.open_commit(&id[..8]);
    phone.until("the commit", |session| {
        session.workbench.git.commit.commit.is_some()
    });
    let commit = phone.session.workbench.git.commit.commit.clone().unwrap();
    assert_eq!(commit.id, id);
    assert!(commit.files.iter().any(|file| file.path == "file.rs"));
    phone.session.open_commit_diff("file.rs", None);
    phone.until("the commit's diff", |session| {
        session.workbench.git.diff.diff.is_some()
    });
    assert!(
        !phone
            .session
            .workbench
            .git
            .diff
            .diff
            .as_ref()
            .unwrap()
            .rows
            .is_empty()
    );
    phone.session.browse(&workspace, "");
    phone.session.load_blame("file.rs", 650);
    phone.until("the blame", |session| session.workbench.git.blame.blame.is_some());
    let blame = &phone.session.workbench.git.blame;
    assert_eq!(blame.line(1).and_then(|(commit, _)| commit).unwrap().id, id);

    // This phone as the host lists it.
    phone.session.load_device();
    phone.until("this phone", |session| session.workbench.device.device.is_some());
    let device = phone.session.workbench.device.device.clone().unwrap();
    assert!(device.current);
    assert_eq!(device.name, "Test phone");

    // What the phone leaves out is refused to a paired device by the host itself.
    let mut probe = Desk::connect_paired(&origin, &credential);
    for (method, params) in [
        ("projects.remove", json!({"path": workspace})),
        ("workspace.createWorktree", json!({"cwd": workspace})),
        // The conversation ledger (budgets and metered spend) stays on the computer.
        ("conversations.usage", json!({"threadId": thread})),
    ] {
        let refused = probe.call(method, params).unwrap_err();
        assert_eq!(refused["code"], "unauthorized", "{method}");
    }
    let revoke_other = probe
        .call("remote.revokeDevice", json!({"deviceId": "local"}))
        .unwrap_err();
    assert_eq!(revoke_other["code"], "bad_request");
    phone.connection.shutdown();
}

/// Side questions, find, `@` suggestions, taking a queued message back, sub-conversations and
/// failure acknowledgement against the real core, plus what this host refuses.
#[test]
#[ignore = "needs ARCO_CORE_FIXTURE; see the module docs"]
fn conversation_operations_reach_a_real_core() {
    let mut fixture = Fixture::start();
    let mut desk = Desk::connect(&fixture);
    desk.call("remote.set", json!({"enabled": true, "lan": true}))
        .unwrap();
    let link = pairing::parse_link(&desk.pairing_link()).unwrap();
    let endpoint = Endpoint::new(link.origin.clone());
    let credential = pair_with(
        &endpoint,
        &link.code.clone().unwrap(),
        &random::proposed_session(),
    )
    .unwrap();
    fixture.sign_in_agent();
    let mut phone = Phone::connect(endpoint, &credential);
    phone.until("hello, lists and the agent", |session| {
        session.link() == &Link::Ready
            && !session.projects.is_empty()
            && session.agents.iter().any(|agent| agent.id == "fake")
    });
    let workspace = phone
        .session
        .visible_projects()
        .find(|project| project.name == "workspace")
        .unwrap()
        .path
        .clone();

    // A conversation with one finished turn.
    phone.session.begin_new_thread(&workspace);
    phone.until("agent options", |session| {
        session.new_thread.agent_id.as_deref() == Some("fake") && !session.new_thread.loading
    });
    let key = new_thread_key(&workspace);
    phone.session.set_draft_text(&key, "Hello from the phone");
    phone.session.start_thread().unwrap();
    phone.until("the started thread", |session| {
        session.draft(&key).is_none()
    });
    let started = phone.session.take_started().unwrap();
    phone.session.open_started(&started);
    let thread = started.thread_id;
    phone.until("an approval request", |session| {
        pending_request(session).is_some()
    });
    let approve = |phone: &mut Phone| {
        let request_id = pending_request(&phone.session).unwrap();
        phone
            .session
            .respond(
                &request_id,
                RequestResolution::Selected {
                    option_id: "allow".into(),
                },
            )
            .unwrap();
        phone.until("the finished turn", |session| {
            pending_request(session).is_none()
                && session
                    .thread
                    .as_ref()
                    .is_some_and(|thread| !thread.is_active())
        });
    };
    approve(&mut phone);
    fn ops(session: &Session) -> &arco_mobile_core::session::ThreadOps {
        &session.thread.as_ref().unwrap().ops
    }

    // A side question is answered beside the conversation.
    phone.session.ask_side("What happened?").unwrap();
    phone.until("the side answer", |session| {
        ops(session).side.entries[0].answer.is_some()
    });
    assert_eq!(
        ops(&phone.session).side.entries[0].answer,
        Some(Ok("Side answer: What happened?".into()))
    );
    // The next one goes to the agent with the first and its answer. After clearing, one does not:
    // this agent repeats all it is given.
    let ask = |phone: &mut Phone, question: &str| {
        phone.session.ask_side(question).unwrap();
        phone.until("the next side answer", |session| {
            !ops(session).side.is_answering()
        });
        let entry = ops(&phone.session).side.entries.last().unwrap();
        entry.answer.clone().unwrap().expect("an answer")
    };
    let answer = ask(&mut phone, "And then?");
    assert!(answer.contains("What happened?"), "{answer}");
    assert!(answer.ends_with("And then?"), "{answer}");
    phone.session.clear_side();
    assert_eq!(ask(&mut phone, "Anew?"), "Side answer: Anew?");

    // Find covers the user's own words.
    phone.session.open_find();
    phone.session.find_text("FROM THE PHONE");
    phone.until("the matches", |session| {
        ops(session)
            .find
            .as_ref()
            .is_some_and(|find| !find.searching() && find.matched == "FROM THE PHONE")
    });
    let found = ops(&phone.session).find.as_ref().unwrap().matches.clone();
    assert_eq!(found.len(), 1);
    let timeline = phone
        .session
        .thread
        .as_ref()
        .unwrap()
        .timeline
        .as_ref()
        .unwrap();
    let user_item = timeline.item(&found[0].item_id).unwrap();
    assert!(matches!(user_item.kind, ItemKind::UserMessage { .. }));
    let user_item = user_item.id.clone();

    // The `@` menu offers the agent's entries and project files.
    phone.session.mention_query(Some("re"));
    phone.until("the @ entries", |session| {
        let mentions = &ops(session).mentions;
        mentions.targets.is_some() && mentions.files_query.as_deref() == Some("re")
    });
    let suggestions = phone.session.mention_suggestions();
    assert!(
        suggestions.iter().any(|entry| entry.insert == "$review "),
        "{suggestions:?}"
    );
    assert!(
        suggestions
            .iter()
            .any(|entry| entry.path.as_deref() == Some("README.md")),
        "{suggestions:?}"
    );
    phone.session.mention_query(None);

    // This host refuses to edit history while the agent's background work runs. The draft
    // stays as it was. The request names the newest message seen when the edit was asked.
    phone.session.set_draft_text(&thread, "kept");
    let edit = phone.session.ask_edit(&user_item).unwrap();
    phone.session.edit_from(&edit).unwrap();
    phone.until("the refused edit", |session| !ops(session).rolling_back);
    assert_eq!(phone.session.draft(&thread).unwrap().text, "kept");
    let rollback = phone.sent_params("threads.rollback");
    assert_eq!(rollback.len(), 1);
    assert_eq!(rollback[0]["lastSeenUserMessageId"], user_item.as_str());
    phone.session.set_draft_text(&thread, "");

    // A queued message goes back into the composer.
    phone
        .session
        .set_draft_text(&thread, "Request approval before stop");
    phone.session.send().unwrap();
    phone.until("a turn waiting for approval", |session| {
        session.draft(&thread).is_none() && pending_request(session).is_some()
    });
    phone.session.set_draft_text(&thread, "Take me back");
    phone.session.send_as(SendMode::Queue).unwrap();
    phone.until("the queued message", |session| {
        session.draft(&thread).is_none()
            && session
                .thread
                .as_ref()
                .is_some_and(|thread| thread.queue.len() == 1)
    });
    let queue_id = phone.session.thread.as_ref().unwrap().queue[0].id.clone();
    phone.session.edit_queued(&queue_id).unwrap();
    phone.until("the message back in the composer", |session| {
        session
            .thread
            .as_ref()
            .is_some_and(|thread| thread.queue.is_empty())
            && session
                .draft(&thread)
                .is_some_and(|draft| draft.text == "Take me back")
    });
    approve(&mut phone);
    phone.session.set_draft_text(&thread, "");

    // The fixture links its external child through the tool output of this conversation.
    let child_file = fixture._root.path().join(".claude/fake-child");
    std::fs::write(&child_file, "Child line one\n").unwrap();
    desk.call("agents.refresh", json!({})).unwrap();
    phone.until("the linked child", |session| {
        session
            .thread
            .as_ref()
            .and_then(|thread| thread.summary.as_ref())
            .is_some_and(|summary| summary.child_count == 1)
    });
    phone.session.show_children();
    phone.until("the sub-conversations", |session| {
        ops(session)
            .children
            .as_ref()
            .is_some_and(|children| !children.loading)
    });
    let children = ops(&phone.session).children.clone().unwrap();
    assert_eq!(children.error, None);
    assert_eq!(children.threads.len(), 1);
    assert_eq!(
        children.threads[0].parent.as_ref().unwrap().thread_id,
        thread
    );

    // A failed turn is acknowledged once the chat screen shows it, and only once.
    phone
        .session
        .set_draft_text(&thread, "Show a reviewable failure");
    phone.session.send().unwrap();
    phone.until("the failure on screen", |session| {
        session.unacknowledged_failure().is_some()
    });
    assert!(phone.sent_params("threads.acknowledgeFailure").is_empty());
    phone.session.acknowledge_seen_failure();
    phone.session.acknowledge_seen_failure();
    phone.until("the acknowledged failure", |session| {
        session
            .thread
            .as_ref()
            .and_then(|thread| thread.summary.as_ref())
            .is_some_and(|summary| {
                summary.status == arco_mobile_core::proto::ThreadStatus::Error
                    && summary.unseen_failure_id.is_none()
            })
    });
    assert_eq!(phone.sent_params("threads.acknowledgeFailure").len(), 1);

    // What the fake agent does not offer is refused on the phone, before anything is asked.
    assert_eq!(phone.session.fork(None), Err(Refusal::Unsupported));
    assert_eq!(
        phone.session.begin_rewind(&user_item),
        Err(Refusal::Unsupported)
    );
    phone.flush();
    assert!(phone.sent_params("threads.fork").is_empty());
    assert!(phone.sent_params("threads.rewindFiles").is_empty());
    phone.connection.shutdown();
    std::fs::remove_file(child_file).unwrap();
}
