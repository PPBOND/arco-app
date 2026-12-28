//! A second link to the host for large reads. It opens with the first picture and closes once it
//! has been quiet for a while. While it is open, files, diffs and older pages use it too. A read that
//! it could not finish goes back to the main link, which serves it as if it had come there. Reads
//! change nothing on the host, so asking again is safe.

use std::{collections::HashMap, convert::Infallible, future::pending, time::Duration};

use tokio::{
    sync::mpsc,
    time::{Instant, sleep, sleep_until, timeout, timeout_at},
};

use super::{
    EventSink, HandshakeError, HelloParams, INTERNAL_ID_BASE, NetEvent, Outgoing, Route, Wire,
    handshake,
};
use crate::rpc::{Failure, Frame, ReplyKind};

const QUIET: Duration = Duration::from_secs(60);
/// How long opening may hold back a read that the main link could serve.
const OPEN: Duration = Duration::from_secs(5);
/// Without a sign of the host for this long while it owes an answer, it is asked for one. After as
/// long again the link is given up. Some reads take the host a while to work out.
const SILENCE: Duration = Duration::from_secs(10);
/// After a failure, reads stay on the main link for this long.
const PAUSE: Duration = Duration::from_secs(30);
/// The longest side of a small picture, in pixels.
const THUMBNAIL: u64 = 720;

/// The main link's end.
pub(super) struct Link {
    reads: mpsc::UnboundedSender<Outgoing>,
    back: mpsc::UnboundedReceiver<Outgoing>,
}

impl Link {
    /// Hands a read over, or returns it when nothing takes it.
    pub(super) fn take(&self, read: Outgoing) -> Option<Outgoing> {
        self.reads.send(read).err().map(|refused| refused.0)
    }

    /// The reads that came back and that the main link did not get to.
    pub(super) fn unserved(mut self) -> impl Iterator<Item = (u64, ReplyKind)> {
        std::iter::from_fn(move || self.back.try_recv().ok()).map(|read| (read.id, read.kind))
    }
}

/// The next read that comes back, for `select!`. Waits forever without a second link.
pub(super) async fn returned(link: &mut Option<&mut Link>) -> Option<Outgoing> {
    match link {
        Some(link) => link.back.recv().await,
        None => pending().await,
    }
}

/// Opens the second link. It says hello like the main one, for content alone.
pub(super) async fn open(route: &Route, hello: &HelloParams) -> Result<Wire, HandshakeError> {
    let hello = HelloParams {
        content_only: Some(true),
        ..hello.clone()
    };
    handshake(route, &hello).await.map(|(wire, ..)| wire)
}

/// How a read is served while the second link is closed. Opening takes several round trips.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    /// Text, which is through the main link before another one is open.
    Small,
    /// A small picture. More tend to follow, so the link opens beside it.
    Thumbnail,
    /// Worth the wait.
    Large,
}

fn size(read: &Outgoing) -> Size {
    let edge = read.params.get("edge").and_then(serde_json::Value::as_u64);
    match edge {
        Some(edge) if edge <= THUMBNAIL => Size::Thumbnail,
        Some(_) => Size::Large,
        None if read.method == "threads.readImage" => Size::Large,
        None => Size::Small,
    }
}

pub(super) struct Reads {
    asked: mpsc::UnboundedReceiver<Outgoing>,
    back: mpsc::UnboundedSender<Outgoing>,
    /// For the second link, and not answered yet.
    pending: HashMap<u64, Outgoing>,
    quiet: Duration,
    silence: Duration,
}

impl Reads {
    pub(super) fn new() -> (Link, Self) {
        let (reads, asked) = mpsc::unbounded_channel();
        let (returned, back) = mpsc::unbounded_channel();
        let served = Self {
            asked,
            back: returned,
            pending: HashMap::new(),
            quiet: QUIET,
            silence: SILENCE,
        };
        (Link { reads, back }, served)
    }

    /// Runs beside the main link until that one ends.
    pub(super) async fn serve(
        &mut self,
        open: impl AsyncFn() -> Result<Wire, HandshakeError>,
        sink: &impl EventSink,
    ) -> Infallible {
        loop {
            let Some(first) = self.asked.recv().await else {
                match pending::<Infallible>().await {}
            };
            let small = size(&first) == Size::Small;
            self.hold(first);
            if small {
                continue;
            }
            if let Some(mut wire) = self.open(open()).await
                && self.exchange(&mut wire, sink).await.is_some()
            {
                continue;
            }
            for read in self.unfinished() {
                self.hand_back(read);
            }
            self.pending.clear();
            let resume = Instant::now() + PAUSE;
            while let Ok(Some(read)) = timeout_at(resume, self.asked.recv()).await {
                self.hand_back(read);
            }
        }
    }

    async fn open(
        &mut self,
        opening: impl Future<Output = Result<Wire, HandshakeError>>,
    ) -> Option<Wire> {
        let opening = timeout(OPEN, opening);
        tokio::pin!(opening);
        loop {
            tokio::select! {
                opened = &mut opening => return opened.ok()?.ok(),
                Some(read) = self.asked.recv() => self.hold(read),
            }
        }
    }

    /// Keeps a large read for the second link while that is not open. Others do not wait.
    fn hold(&mut self, read: Outgoing) {
        if size(&read) == Size::Large {
            self.pending.insert(read.id, read);
        } else {
            self.hand_back(read);
        }
    }

    /// `Some` once nothing was asked for a while, `None` when the link failed.
    async fn exchange(&mut self, wire: &mut Wire, sink: &impl EventSink) -> Option<()> {
        for read in self.unfinished() {
            wire.send(read.id, &read.method, &read.params).await.ok()?;
        }
        let mut waiting_since = Instant::now();
        let mut pings = INTERNAL_ID_BASE;
        let mut pinged: Option<Instant> = None;
        loop {
            let busy = !self.pending.is_empty();
            let heard = wire.heard_at().max(waiting_since);
            pinged = pinged.filter(|at| heard <= *at);
            let check = pinged.unwrap_or(heard) + self.silence;
            tokio::select! {
                Some(read) = self.asked.recv() => {
                    if !busy {
                        waiting_since = Instant::now();
                    }
                    self.pending.insert(read.id, read.clone());
                    wire.send(read.id, &read.method, &read.params).await.ok()?;
                }
                message = wire.recv() => {
                    let (Frame::Reply { id, result }, bytes) = message.ok()? else {
                        continue;
                    };
                    let Some(read) = self.pending.remove(&id) else {
                        continue;
                    };
                    let result = match result {
                        Ok(body) => body.decode(read.kind),
                        Err(error) => Err(Failure::from(error)),
                    };
                    // The phone may pause here for as long as it is in the background.
                    sink.send_frame(NetEvent::Reply { id, result }, bytes).await;
                    waiting_since = Instant::now();
                }
                _ = sleep_until(check), if busy => {
                    // A part of a large answer counts, though `recv` returns only the whole.
                    if wire.heard_at() > heard {
                        continue;
                    }
                    if pinged.is_some() {
                        return None;
                    }
                    pings += 1;
                    pinged = Some(Instant::now());
                    wire.send(pings, "app.ping", &serde_json::json!({})).await.ok()?;
                }
                _ = sleep(self.quiet), if !busy => return Some(()),
            }
        }
    }

    fn unfinished(&self) -> Vec<Outgoing> {
        let mut reads: Vec<Outgoing> = self.pending.values().cloned().collect();
        reads.sort_unstable_by_key(|read| read.id);
        reads
    }

    fn hand_back(&self, read: Outgoing) {
        // Without a main link nobody takes it, and nobody waits for it.
        let _ = self.back.send(read);
    }

    /// The reads still here once the main link ended. Nothing will answer them either.
    pub(super) fn unanswered(mut self) -> impl Iterator<Item = (u64, ReplyKind)> {
        let asked = std::iter::from_fn(move || self.asked.try_recv().ok());
        self.pending
            .into_values()
            .chain(asked)
            .map(|read| (read.id, read.kind))
    }
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
