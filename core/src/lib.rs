//! Platform-neutral client for Arco Mobile.
//!
//! The crate never draws anything. It parses pairing links and relay invitations, talks to one
//! Arco host directly over HTTPS and a WebSocket or through an Arco relay, and keeps the state the
//! screens render: projects, threads, one open timeline, drafts, pending approvals and read-only
//! workspace previews. User-facing text follows [`i18n`].
//!
//! [`session::Session`] is a sans-IO state machine. The app feeds it [`net::NetEvent`]s and user
//! actions, then forwards the requests it queues to the connection thread in [`net`]. Tests drive
//! the same state machine with recorded frames or a real Arco core.

pub mod drafts;
pub mod hosts;
pub mod http;
pub mod i18n;
pub mod media;
pub mod net;
pub mod options;
pub mod pairing;
pub mod random;
pub mod relay;
pub mod rpc;
pub mod session;
pub mod timeline;
pub mod usage;
pub mod workbench;
pub mod workflows;

pub use arco_proto as proto;

/// Milliseconds since the Unix epoch, the unit the Arco protocol uses for timestamps.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}
