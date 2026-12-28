//! Both links of one phone over in-memory relay circuits. Nothing here opens a socket to a relay.

use std::{cell::Cell, rc::Rc, time::Duration};

use arco_relay_client::Connection;
use serde_json::{Value, json};
use tokio::{
    sync::{Semaphore, mpsc},
    task::{JoinHandle, LocalSet, spawn_local},
    time::{sleep, timeout},
};

use super::*;
use crate::net::{
    Command, Outcome, exchange,
    tests::{answer, next_request, relay_circuit},
};

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(40);

/// A connected phone and the host's end of its links.
struct Phone {
    commands: mpsc::UnboundedSender<Command>,
    main: Connection,
    /// Each second link once it is open.
    links: mpsc::UnboundedReceiver<Connection>,
    /// Second links open while this has permits.
    gate: Rc<Semaphore>,
    attempts: Rc<Cell<usize>>,
    events: mpsc::UnboundedReceiver<NetEvent>,
    running: JoinHandle<Outcome>,
}

impl Phone {
    /// `reachable` says for each attempt whether a second link can open.
    async fn new(quiet: Duration, silence: Duration, reachable: &'static [bool]) -> Self {
        let (wire, main) = relay_circuit().await;
        let (commands, mut asked) = mpsc::unbounded_channel();
        let (opened, links) = mpsc::unbounded_channel();
        let (sent, events) = mpsc::unbounded_channel();
        let gate = Rc::new(Semaphore::new(1));
        let attempts = Rc::new(Cell::new(0));
        let (entry, count) = (gate.clone(), attempts.clone());
        let running = spawn_local(async move {
            let (link, mut reads) = Reads::new();
            (reads.quiet, reads.silence) = (quiet, silence);
            let open = async || {
                let attempt = count.replace(count.get() + 1);
                let _entry = entry.acquire().await.unwrap();
                if !reachable.get(attempt).is_some_and(|reachable| *reachable) {
                    return Err(HandshakeError::Failed("unreachable".into()));
                }
                let (wire, host) = relay_circuit().await;
                opened.send(host).unwrap();
                Ok(wire)
            };
            let sink = move |event: NetEvent| {
                let _ = sent.send(event);
            };
            exchange(wire, Some((link, reads)), open, &mut asked, &sink).await
        });
        Self {
            commands,
            main,
            links,
            gate,
            attempts,
            events,
            running,
        }
    }

    fn ask(&self, id: u64, method: &str, params: Value) {
        self.commands
            .send(Command::Request(Outgoing {
                id,
                kind: ReplyKind::Empty,
                method: method.into(),
                params,
            }))
            .unwrap();
    }

    async fn link(&mut self) -> Connection {
        timeout(Duration::from_secs(5), self.links.recv())
            .await
            .expect("a second link opens")
            .unwrap()
    }

    /// The ID of the next answer, and whether it is a result.
    async fn answered(&mut self) -> (u64, bool) {
        match timeout(Duration::from_secs(5), self.events.recv()).await {
            Ok(Some(NetEvent::Reply { id, result })) => (id, result.is_ok()),
            other => panic!("expected an answer: {other:?}"),
        }
    }
}

async fn asks(host: &mut Connection, id: u64, method: &str) {
    let request = next_request(host).await;
    assert_eq!(
        (&request["id"], &request["method"]),
        (&json!(id), &json!(method))
    );
}

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

#[tokio::test]
async fn large_reads_leave_the_main_link_free() {
    local(async {
        let mut phone = Phone::new(LONG, LONG, &[true]).await;
        phone.ask(
            1,
            "workspace.readFile",
            json!({"path": "a.png", "edge": 2048}),
        );
        phone.ask(2, "threads.readImage", json!({"edge": 2048}));
        phone.ask(3, "threads.send", json!({}));
        let mut content = phone.link().await;
        asks(&mut content, 1, "workspace.readFile").await;
        asks(&mut content, 2, "threads.readImage").await;
        // The main link answers while both reads are still on their way.
        asks(&mut phone.main, 3, "threads.send").await;
        answer(&mut phone.main, 3, json!({})).await;
        assert_eq!(phone.answered().await, (3, true));
        answer(&mut content, 2, json!({})).await;
        assert_eq!(phone.answered().await, (2, true));
        phone.commands.send(Command::Shutdown).unwrap();
        assert_eq!(phone.answered().await, (1, false));
        assert!(matches!(phone.running.await.unwrap(), Outcome::Shutdown));
    })
    .await;
}

#[tokio::test]
async fn small_reads_do_not_wait_until_the_second_link_is_open() {
    local(async {
        let mut phone = Phone::new(LONG, LONG, &[true]).await;
        let gate = phone.gate.clone();
        let closed = gate.acquire().await.unwrap();
        // Text alone opens no second link.
        phone.ask(1, "threads.items", json!({}));
        phone.ask(
            2,
            "workspace.readFile",
            json!({"path": "a.rs", "edge": null}),
        );
        asks(&mut phone.main, 1, "threads.items").await;
        asks(&mut phone.main, 2, "workspace.readFile").await;
        assert_eq!(phone.attempts.get(), 0);
        phone.ask(3, "threads.readImage", json!({"edge": 480}));
        phone.ask(4, "threads.readImage", json!({"edge": 2048}));
        phone.ask(5, "threads.items", json!({}));
        asks(&mut phone.main, 3, "threads.readImage").await;
        asks(&mut phone.main, 5, "threads.items").await;
        drop(closed);
        let mut content = phone.link().await;
        asks(&mut content, 4, "threads.readImage").await;
        phone.ask(6, "threads.readImage", json!({"edge": 480}));
        phone.ask(7, "threads.items", json!({}));
        asks(&mut content, 6, "threads.readImage").await;
        asks(&mut content, 7, "threads.items").await;
        assert_eq!(phone.attempts.get(), 1);
    })
    .await;
}

#[tokio::test]
async fn a_failed_second_link_gives_its_reads_back() {
    local(async {
        let mut phone = Phone::new(LONG, LONG, &[true]).await;
        phone.ask(1, "threads.readImage", json!({}));
        phone.ask(2, "workspace.readFile", json!({"edge": 2048}));
        let mut content = phone.link().await;
        asks(&mut content, 1, "threads.readImage").await;
        asks(&mut content, 2, "workspace.readFile").await;
        answer(&mut content, 1, json!({})).await;
        assert_eq!(phone.answered().await, (1, true));
        drop(content);
        // Only the unanswered read is asked again, and later ones do not wait for another link.
        asks(&mut phone.main, 2, "workspace.readFile").await;
        answer(&mut phone.main, 2, json!({})).await;
        assert_eq!(phone.answered().await, (2, true));
        phone.ask(3, "threads.readImage", json!({}));
        asks(&mut phone.main, 3, "threads.readImage").await;
        assert_eq!(phone.attempts.get(), 1);
    })
    .await;
}

#[tokio::test]
async fn reads_use_the_main_link_when_no_second_one_opens() {
    local(async {
        let mut phone = Phone::new(LONG, LONG, &[false]).await;
        phone.ask(1, "threads.readImage", json!({}));
        asks(&mut phone.main, 1, "threads.readImage").await;
        answer(&mut phone.main, 1, json!({})).await;
        assert_eq!(phone.answered().await, (1, true));
    })
    .await;
}

#[tokio::test]
async fn a_quiet_second_link_closes_and_opens_again() {
    local(async {
        let mut phone = Phone::new(SHORT, LONG, &[true, true]).await;
        for id in 1..3 {
            phone.ask(id, "threads.readImage", json!({}));
            let mut content = phone.link().await;
            asks(&mut content, id, "threads.readImage").await;
            // A read that takes longer than the quiet spell keeps the link.
            sleep(3 * SHORT).await;
            answer(&mut content, id, json!({})).await;
            assert_eq!(phone.answered().await, (id, true));
            let end = timeout(Duration::from_secs(5), content.recv_bytes()).await;
            assert!(end.expect("the link closes").is_err());
        }
    })
    .await;
}

#[tokio::test]
async fn a_silent_link_is_asked_for_a_sign_before_it_is_given_up() {
    local(async {
        let mut phone = Phone::new(LONG, SHORT, &[true]).await;
        phone.ask(1, "threads.readImage", json!({}));
        let mut content = phone.link().await;
        asks(&mut content, 1, "threads.readImage").await;
        // The host works on it for longer than a silent link would be kept.
        for _ in 0..3 {
            let ping = next_request(&mut content).await;
            assert_eq!(ping["method"], "app.ping");
            answer(&mut content, ping["id"].as_u64().unwrap(), json!({})).await;
        }
        assert!(phone.events.try_recv().is_err());
        assert_eq!(next_request(&mut content).await["method"], "app.ping");
        asks(&mut phone.main, 1, "threads.readImage").await;
    })
    .await;
}

#[tokio::test]
async fn a_lost_main_link_fails_every_read() {
    local(async {
        let mut phone = Phone::new(LONG, LONG, &[true]).await;
        for id in 1..4 {
            phone.ask(id, "threads.readImage", json!({}));
        }
        let mut content = phone.link().await;
        for id in 1..4 {
            asks(&mut content, id, "threads.readImage").await;
        }
        phone.ask(9, "threads.list", json!({}));
        asks(&mut phone.main, 9, "threads.list").await;
        let Phone {
            main,
            mut events,
            running,
            commands: _commands,
            ..
        } = phone;
        drop(main);
        assert!(matches!(
            running.await.unwrap(),
            Outcome::Lost {
                was_ready: true,
                ..
            }
        ));
        for id in [1, 2, 3, 9] {
            assert!(matches!(
                events.recv().await,
                Some(NetEvent::Reply { id: failed, result: Err(Failure::Disconnected) }) if failed == id
            ));
        }
    })
    .await;
}
