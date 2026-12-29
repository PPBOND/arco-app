//! Network I/O for one host: TLS, the authentication calls, the RPC WebSocket and the relay.
//!
//! Every connection runs on its own thread with a single-threaded Tokio runtime, so a slow host
//! never blocks the UI and two hosts never share a socket. The thread owns reconnection: it
//! retries with jittered backoff, completes `app.hello` before reporting [`NetEvent::Ready`],
//! sends `app.ping` heartbeats like the web client, reports how long the hello and each
//! heartbeat took to be answered, and decodes replies with the [`ReplyKind`] the session
//! registered. A [`Route`] reaches the host directly with a session from pairing, or
//! through an Arco relay with this phone's key and binary RPC packets.
//!
//! Answers on one link arrive in the order the host sent them, so a picture holds up everything
//! after it. Where the host offers it, such reads go over a second link, see [`content`]. Requests
//! go out while the link receives: a picture takes a minute on a weak uplink, and events and
//! answers do not wait for it.

use std::{
    collections::{HashMap, VecDeque},
    future::poll_fn,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    task::{Context, Poll},
    thread::JoinHandle,
    time::Duration,
};

use arco_proto::{
    PROTOCOL_VERSION, ThreadEvent,
    rpc::{AppInfo, AuthSession, ErrorCode, HelloParams, ServerEvent, reads_content},
};
use arco_relay_client::{Target, Untrusted, packet};
use futures_util::{SinkExt, StreamExt};
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    sync::{Notify, mpsc},
    time::{Instant, sleep, sleep_until, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
    },
};
use zeroize::Zeroizing;

use crate::{
    http,
    pairing::{self, HostOrigin, PairFailure, PairRequest},
    relay,
    rpc::{self, Failure, Frame, Reply, ReplyKind},
    session::Outgoing,
    tr, trf,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
const HEARTBEAT_TIMEOUT_CLOSE_CODE: u16 = 4000;
/// The slowest upload the phone waits for, in bytes a second: the edge of a mobile network.
const UPLOAD_RATE: f64 = 8.0 * 1024.0;
/// The longest it waits for one message on a direct link. A relay link tells how far it is.
const UPLOAD_PATIENCE: Duration = Duration::from_secs(120);
const MAX_BACKOFF: Duration = Duration::from_secs(10);
/// The host accepts frames up to 32 MiB; a history page can come close.
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const INBOX_MAX_EVENTS: usize = 256;
const INBOX_MAX_BYTES: usize = 4 * 1024 * 1024;
/// IDs this module uses for `app.hello` and `app.ping`, far above the session's own counter.
const INTERNAL_ID_BASE: u64 = 1 << 52;

/// The HTTPS address of a host that serves paired devices itself.
#[derive(Clone)]
pub struct Endpoint {
    pub origin: HostOrigin,
    pub tls: Arc<ClientConfig>,
    /// Connect here instead of resolving the origin's host. Tests use it to reach a local proxy;
    /// the app never sets it.
    pub connect_to: Option<SocketAddr>,
}

impl Endpoint {
    pub fn new(origin: HostOrigin) -> Self {
        Self {
            origin,
            tls: default_tls(),
            connect_to: None,
        }
    }
}

/// TLS 1.2 and 1.3 with ring and the Mozilla root store. Certificates are always verified.
pub fn default_tls() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            Arc::new(tls_with_roots(roots))
        })
        .clone()
}

/// A client configuration trusting exactly `roots`.
pub fn tls_with_roots(roots: RootCertStore) -> ClientConfig {
    // rustls marks ring as lacking post-quantum key exchange. aws-lc-rs would add CMake and NASM
    // to every Android and iOS build; ring is what Moly ships on both and still verifies fully.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

enum Link {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

struct Stream {
    link: Link,
    /// When the host last sent anything, a part of a large frame included.
    heard: Instant,
}

impl Stream {
    fn new(link: Link) -> Self {
        Self {
            link,
            heard: Instant::now(),
        }
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let read = match &mut this.link {
            Link::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Link::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        };
        if buf.filled().len() > before {
            this.heard = Instant::now();
        }
        read
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.get_mut().link {
            Link::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Link::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().link {
            Link::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Link::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().link {
            Link::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Link::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

async fn open(endpoint: &Endpoint) -> io::Result<Stream> {
    let connect = async {
        let tcp = match endpoint.connect_to {
            Some(address) => TcpStream::connect(address).await?,
            None => {
                let host = endpoint.origin.host().trim_matches(['[', ']']);
                TcpStream::connect((host, endpoint.origin.port())).await?
            }
        };
        tcp.set_nodelay(true)?;
        if !endpoint.origin.is_secure() {
            return Ok(Stream::new(Link::Plain(tcp)));
        }
        let host = endpoint.origin.host().trim_matches(['[', ']']).to_owned();
        let name = ServerName::try_from(host)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let tls = TlsConnector::from(endpoint.tls.clone())
            .connect(name, tcp)
            .await?;
        Ok(Stream::new(Link::Tls(Box::new(tls))))
    };
    timeout(CONNECT_TIMEOUT, connect)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "connecting timed out"))?
}

/// How the connection thread reaches its host.
pub enum Route {
    /// The host's own HTTPS listener, with the session from `POST /api/auth/pair`.
    Direct { endpoint: Endpoint, session: String },
    /// An Arco relay, authenticated with this phone's key and pinned to the host's key.
    Relay(RelayRoute),
}

pub struct RelayRoute {
    pub target: Target,
    pub key: Zeroizing<[u8; 32]>,
    /// The device ID the host assigned. `None` while pairing awaited the host's answer: the first
    /// connection the host accepts reports it in [`NetEvent::Ready`].
    pub device_id: Option<String>,
}

fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

async fn auth_call(
    endpoint: &Endpoint,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<&[u8]>,
) -> io::Result<http::Response> {
    let call = async {
        let mut stream = open(endpoint).await?;
        let authority = endpoint.origin.authority();
        http::request(&mut stream, method, &authority, path, bearer, body).await
    };
    timeout(AUTH_TIMEOUT, call)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the host did not answer in time"))?
}

/// Sends `POST /api/auth/pair`. Blocks; call it off the UI thread.
pub fn pair(endpoint: &Endpoint, request: &PairRequest) -> Result<AuthSession, PairFailure> {
    let body = serde_json::to_vec(request).expect("pair requests serialize");
    let response = runtime()
        .and_then(|runtime| {
            runtime.block_on(auth_call(
                endpoint,
                "POST",
                "/api/auth/pair",
                None,
                Some(&body),
            ))
        })
        .map_err(|error| PairFailure::Network(describe_io(&error)))?;
    pairing::pair_outcome(response.status, &response.body)
}

/// What `GET /api/auth/session` says about a stored credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCheck {
    Valid,
    /// 401: the host no longer knows this device. The credential should be dropped.
    Rejected,
    /// 403: the host does not serve paired devices at this address right now.
    Forbidden,
    Failed(String),
}

pub async fn check_session(endpoint: &Endpoint, session: &str) -> SessionCheck {
    match auth_call(endpoint, "GET", "/api/auth/session", Some(session), None).await {
        Ok(response) if response.status == 200 => SessionCheck::Valid,
        Ok(response) if response.status == 401 => SessionCheck::Rejected,
        Ok(response) if response.status == 403 => SessionCheck::Forbidden,
        Ok(response) => SessionCheck::Failed(trf!(
            "主机返回 HTTP {}",
            "The host answered HTTP {}",
            response.status
        )),
        Err(error) => SessionCheck::Failed(describe_io(&error)),
    }
}

fn describe_io(error: &io::Error) -> String {
    match error.get_ref() {
        Some(inner) => inner.to_string(),
        None => error.to_string(),
    }
}

/// What the connection thread reports, in order.
// Only `Ready` is large, and it comes once for a link.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum NetEvent {
    Connecting {
        attempt: u32,
    },
    /// `app.hello` succeeded. Every earlier request has already been answered or failed.
    Ready {
        info: AppInfo,
        /// On a relay route, the device ID the host authenticated this phone as.
        device_id: Option<String>,
    },
    /// How long the host took to answer `app.hello` (right after [`NetEvent::Ready`]) or a
    /// heartbeat `app.ping` on the open link, through the relay on a relay route. Measuring
    /// sends nothing of its own.
    Latency {
        round_trip: Duration,
    },
    Reply {
        id: u64,
        result: Result<Reply, Failure>,
    },
    Event(Box<ServerEvent>),
    TextDeltas(TextDeltas),
    /// A thread event this build cannot read. It still takes its place in the `seq` order.
    SkippedThreadEvent {
        thread_id: String,
        seq: u64,
    },
    /// The connection is down. Requests sent on it have failed with [`Failure::Disconnected`].
    Offline {
        reason: String,
        retry_in: Duration,
    },
    /// The host no longer accepts this device's credential, or a relay peer could not prove the
    /// host's key. The thread stops retrying.
    CredentialRejected,
}

/// Adjacent text events for the same item. The byte offsets let a snapshot
/// discard the prefix it already contains, including when it covers part of a run.
#[derive(Debug, Clone)]
pub struct TextDeltas {
    pub(crate) thread_id: String,
    pub(crate) item_id: String,
    pub(crate) first_seq: u64,
    pub(crate) text: String,
    pub(crate) ends: Vec<usize>,
}

impl NetEvent {
    pub fn is_text_delta(&self) -> bool {
        matches!(self, Self::TextDeltas(_))
            || matches!(self, Self::Event(event) if matches!(
                event.as_ref(),
                ServerEvent::Thread { event: ThreadEvent::TextDelta { .. }, .. }
            ))
    }

    pub(crate) fn thread_event_count(&self) -> usize {
        match self {
            Self::TextDeltas(run) => run.ends.len(),
            Self::SkippedThreadEvent { .. } => 1,
            Self::Event(event) => usize::from(matches!(**event, ServerEvent::Thread { .. })),
            _ => 0,
        }
    }

    fn text_delta_bytes(&self) -> Option<usize> {
        let Self::Event(event) = self else {
            return None;
        };
        let ServerEvent::Thread {
            event: ThreadEvent::TextDelta { delta, .. },
            ..
        } = event.as_ref()
        else {
            return None;
        };
        Some(delta.len() + std::mem::size_of::<usize>())
    }

    // Runs stay small even if the UI is suspended. An event too large to join still
    // takes its normal place in sequence and is handled by the backlog policy.
    pub(crate) fn merge_text_delta(&mut self, next: &Self) -> bool {
        const MAX_EVENTS: usize = 64;
        const MAX_BYTES: usize = 64 * 1024;
        let Self::Event(next) = next else {
            return false;
        };
        let ServerEvent::Thread {
            thread_id: next_thread,
            seq: next_seq,
            event:
                ThreadEvent::TextDelta {
                    item_id: next_item,
                    delta: next_text,
                },
        } = next.as_ref()
        else {
            return false;
        };
        match self {
            Self::TextDeltas(run) => {
                if run.thread_id != *next_thread
                    || run.item_id != *next_item
                    || run.ends.len() >= MAX_EVENTS
                    || run.first_seq.checked_add(run.ends.len() as u64) != Some(*next_seq)
                    || run.text.len().saturating_add(next_text.len()) > MAX_BYTES
                {
                    return false;
                }
                run.text.push_str(next_text);
                run.ends.push(run.text.len());
            }
            Self::Event(event) => {
                let ServerEvent::Thread {
                    thread_id,
                    seq,
                    event: ThreadEvent::TextDelta { item_id, delta },
                } = event.as_mut()
                else {
                    return false;
                };
                if thread_id.as_str() != next_thread.as_str()
                    || item_id.as_str() != next_item.as_str()
                    || seq.checked_add(1) != Some(*next_seq)
                    || delta.len().saturating_add(next_text.len()) > MAX_BYTES
                {
                    return false;
                }
                let mut text = std::mem::take(delta);
                let first_end = text.len();
                text.push_str(next_text);
                let ends = vec![first_end, text.len()];
                *self = Self::TextDeltas(TextDeltas {
                    thread_id: std::mem::take(thread_id),
                    item_id: std::mem::take(item_id),
                    first_seq: *seq,
                    text,
                    ends,
                });
            }
            _ => return false,
        }
        true
    }
}

#[derive(Default)]
struct InboxState {
    events: Vec<NetEvent>,
    bytes: usize,
    closed: bool,
}

/// One connection's ordered queue. The first event wakes the UI. Later arrivals
/// before the drain can join it without posting another signal.
#[derive(Default)]
struct NetInbox {
    state: Mutex<InboxState>,
    room: Notify,
}

impl NetInbox {
    fn try_push(&self, event: &mut Option<NetEvent>, wire_bytes: usize) -> Option<bool> {
        let mut state = self.state.lock().unwrap();
        if state.closed {
            return Some(false);
        }
        let next = event.as_ref().unwrap();
        if let Some(extra) = next.text_delta_bytes()
            && state.bytes.saturating_add(extra) <= INBOX_MAX_BYTES
            && state
                .events
                .last_mut()
                .is_some_and(|last| last.merge_text_delta(next))
        {
            state.bytes += extra;
            return Some(false);
        }
        let bytes = wire_bytes.saturating_add(std::mem::size_of::<NetEvent>());
        let wake = state.events.is_empty();
        // A single large history page passes through an empty queue. Every other
        // reliable update waits for space and keeps its place after that page.
        if state.events.len() >= INBOX_MAX_EVENTS
            || (!wake && state.bytes.saturating_add(bytes) > INBOX_MAX_BYTES)
        {
            return None;
        }
        state.bytes += bytes;
        state.events.push(event.take().unwrap());
        Some(wake)
    }

    async fn push(&self, event: NetEvent, wire_bytes: usize) -> (bool, Duration) {
        let mut event = Some(event);
        if let Some(wake) = self.try_push(&mut event, wire_bytes) {
            return (wake, Duration::ZERO);
        }
        let start = Instant::now();
        loop {
            let room = self.room.notified();
            tokio::pin!(room);
            room.as_mut().enable();
            if let Some(wake) = self.try_push(&mut event, wire_bytes) {
                return (wake, start.elapsed());
            }
            room.await;
        }
    }

    fn take(&self) -> Vec<NetEvent> {
        let mut state = self.state.lock().unwrap();
        let events = std::mem::take(&mut state.events);
        state.bytes = 0;
        drop(state);
        if !events.is_empty() {
            self.room.notify_waiters();
        }
        events
    }

    fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.room.notify_waiters();
    }
}

trait EventSink {
    /// Returns how long receiving was paused while waiting for space in the UI queue.
    async fn send_frame(&self, event: NetEvent, wire_bytes: usize) -> Duration;

    async fn send(&self, event: NetEvent) {
        self.send_frame(event, 0).await;
    }
}

impl<F: Fn(NetEvent)> EventSink for F {
    async fn send_frame(&self, event: NetEvent, _wire_bytes: usize) -> Duration {
        self(event);
        Duration::ZERO
    }
}

struct BufferedSink<F> {
    inbox: Arc<NetInbox>,
    wake: F,
}

impl<F: Fn()> EventSink for BufferedSink<F> {
    async fn send_frame(&self, event: NetEvent, wire_bytes: usize) -> Duration {
        let (wake, waited) = self.inbox.push(event, wire_bytes).await;
        if wake {
            (self.wake)();
        }
        waited
    }
}

enum Command {
    Request(Outgoing),
    /// Skip the remaining backoff, or confirm an open socket with a heartbeat.
    Reconnect,
    Shutdown,
}

/// A running connection thread. Dropping it stops the thread without waiting for it.
pub struct Connection {
    commands: mpsc::UnboundedSender<Command>,
    thread: Option<JoinHandle<()>>,
    inbox: Option<Arc<NetInbox>>,
}

impl Connection {
    /// Starts connecting. `sink` runs on the connection thread for every [`NetEvent`].
    pub fn start(
        route: Route,
        client_name: String,
        sink: impl Fn(NetEvent) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start_with(route, client_name, None, sink)
    }

    /// Starts the UI connection. The device model is a display hint in the hello.
    pub fn start_buffered(
        route: Route,
        client_name: String,
        device_model: Option<String>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let inbox = Arc::new(NetInbox::default());
        let sink = BufferedSink {
            inbox: inbox.clone(),
            wake,
        };
        let mut connection = Self::start_with(route, client_name, device_model, sink)?;
        connection.inbox = Some(inbox);
        Ok(connection)
    }

    /// Drains this connection's buffered events in order.
    pub fn take_events(&self) -> Vec<NetEvent> {
        self.inbox
            .as_ref()
            .map_or_else(Vec::new, |inbox| inbox.take())
    }

    fn start_with(
        route: Route,
        client_name: String,
        device_model: Option<String>,
        sink: impl EventSink + Send + 'static,
    ) -> io::Result<Self> {
        let session = match &route {
            Route::Direct { session, .. } => Some(session.clone()),
            Route::Relay(_) => None,
        };
        let hello = client_hello(client_name, std::env::consts::OS, device_model, session);
        let (commands, receiver) = mpsc::unbounded_channel();
        let runtime = runtime()?;
        let thread = std::thread::Builder::new()
            .name("arco-host".into())
            .spawn(move || {
                runtime.block_on(run(route, hello, receiver, &sink));
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
            inbox: None,
        })
    }

    /// Queues one request. Returns `false` once the thread has stopped; the caller then treats
    /// the request as not sent.
    pub fn request(&self, request: Outgoing) -> bool {
        self.commands.send(Command::Request(request)).is_ok()
    }

    /// Retries immediately, for example when the app returns to the foreground.
    pub fn reconnect_now(&self) {
        let _ = self.commands.send(Command::Reconnect);
    }

    /// Stops the thread and waits for it, at most for one connect timeout.
    pub fn shutdown(mut self) {
        self.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn close(&self) {
        if let Some(inbox) = &self.inbox {
            inbox.close();
        }
        let _ = self.commands.send(Command::Shutdown);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

enum Outcome {
    Shutdown,
    CredentialRejected,
    Lost { reason: String, was_ready: bool },
}

fn client_hello(
    client_name: String,
    platform: &str,
    device_model: Option<String>,
    session: Option<String>,
) -> HelloParams {
    HelloParams {
        client_name,
        device_platform: matches!(platform, "android" | "ios" | "windows")
            .then(|| platform.to_owned()),
        device_model: device_model
            .filter(|model| matches!(platform, "android" | "ios") && !model.trim().is_empty()),
        protocol_version: PROTOCOL_VERSION,
        session,
        // Text takes a fraction of its size through a relay.
        deflate: Some(true),
        content_only: None,
        // The phone shows nothing of these, and an event that it does not know ends a relay link.
        new_events: None,
        tool_summaries: None,
    }
}

async fn run(
    route: Route,
    hello: HelloParams,
    mut commands: mpsc::UnboundedReceiver<Command>,
    sink: &impl EventSink,
) {
    let mut attempt: u32 = 0;
    loop {
        sink.send(NetEvent::Connecting { attempt }).await;
        let outcome = serve(&route, &hello, &mut commands, sink).await;
        match outcome {
            Outcome::Shutdown => return,
            Outcome::CredentialRejected => {
                sink.send(NetEvent::CredentialRejected).await;
                while let Some(command) = commands.recv().await {
                    match command {
                        Command::Request(Outgoing { id, .. }) => {
                            sink.send(NetEvent::Reply {
                                id,
                                result: Err(Failure::NotSent),
                            })
                            .await
                        }
                        Command::Reconnect => {}
                        Command::Shutdown => return,
                    }
                }
                return;
            }
            Outcome::Lost { reason, was_ready } => {
                if was_ready {
                    attempt = 0;
                }
                let delay = backoff(attempt);
                attempt = attempt.saturating_add(1);
                sink.send(NetEvent::Offline {
                    reason,
                    retry_in: delay,
                })
                .await;
                let wake = sleep(delay);
                tokio::pin!(wake);
                loop {
                    tokio::select! {
                        _ = &mut wake => break,
                        command = commands.recv() => match command {
                            None | Some(Command::Shutdown) => return,
                            Some(Command::Request(Outgoing { id, .. })) => sink.send(NetEvent::Reply { id, result: Err(Failure::NotSent) }).await,
                            Some(Command::Reconnect) => {
                                attempt = 0;
                                break;
                            }
                        },
                    }
                }
            }
        }
    }
}

/// `min(10 s, 0.5 s * 2^attempt)` with ±25 % jitter, like the web client.
fn backoff(attempt: u32) -> Duration {
    let base = Duration::from_millis(500)
        .saturating_mul(1u32 << attempt.min(16))
        .min(MAX_BACKOFF);
    let mut byte = [0u8; 1];
    let _ = getrandom::fill(&mut byte);
    base.mul_f64(0.75 + f64::from(byte[0]) / 510.0)
}

type Socket = WebSocketStream<Stream>;

/// A WebSocket straight to the host.
struct Direct {
    socket: Socket,
    /// Requests to write, one after the other.
    queue: VecDeque<String>,
    /// The socket has not got rid of the last one.
    writing: bool,
    upload: Upload,
}

impl Direct {
    fn new(socket: Socket) -> Self {
        Self {
            socket,
            queue: VecDeque::new(),
            writing: false,
            upload: Upload::default(),
        }
    }

    fn poll_write(&mut self, cx: &mut Context<'_>) -> Result<(), tungstenite::Error> {
        loop {
            if self.writing {
                if self.socket.poll_flush_unpin(cx)?.is_pending() {
                    return Ok(());
                }
                self.writing = false;
            }
            if self.queue.is_empty() || self.socket.poll_ready_unpin(cx)?.is_pending() {
                return Ok(());
            }
            if let Some(request) = self.queue.pop_front() {
                self.writing = true;
                self.socket.start_send_unpin(Message::Text(request.into()))?;
            }
        }
    }

    /// The next message. Requests go out meanwhile. Everything under way stays in here, so a
    /// caller may stop waiting.
    async fn next(&mut self) -> Option<Result<Message, tungstenite::Error>> {
        poll_fn(|cx| match self.poll_write(cx) {
            Ok(()) => self.socket.poll_next_unpin(cx),
            Err(error) => Poll::Ready(Some(Err(error))),
        })
        .await
    }
}

/// The connection thread owns both the encoding choice and what is in progress either way.
enum Wire {
    Direct(Box<Direct>),
    Relay(Box<arco_relay_client::Connection>),
}

impl Wire {
    /// Hands over a request. It goes out while [`Self::recv`] waits, after those before it.
    fn send(&mut self, id: u64, method: &str, params: &serde_json::Value) -> Result<(), String> {
        match self {
            Self::Direct(direct) => {
                let request = rpc::request_text(id, method, params);
                direct.upload.wrote(id, request.len(), Instant::now());
                direct.queue.push_back(request);
                Ok(())
            }
            Self::Relay(connection) => packet::request(id, method, params)
                .and_then(|request| connection.queue(request))
                .map_err(|error| relay::describe(&error)),
        }
    }

    /// How many of the requests handed over last have not gone out whole. The host reads whole
    /// ones only, so none of these reached it if the link ends now.
    fn unsent(&self) -> usize {
        match self {
            Self::Direct(direct) => direct.queue.len() + usize::from(direct.writing),
            Self::Relay(connection) => connection.unsent(),
        }
    }

    /// The host may not have all of the requests yet. The answer to a ping would wait behind them.
    fn busy(&self) -> bool {
        match self {
            Self::Direct(direct) => direct.upload.under_way(Instant::now()),
            Self::Relay(connection) => connection.busy(),
        }
    }

    /// Both links retain partial frames across select cancellation.
    async fn recv(&mut self) -> Result<(Frame, usize), String> {
        match self {
            Self::Direct(direct) => loop {
                match direct.next().await {
                    Some(Ok(Message::Text(text))) => {
                        let frame = rpc::parse_frame(&text).unwrap_or(Frame::Ignored);
                        if let Frame::Reply { id, .. } = &frame {
                            direct.upload.answered(*id);
                        }
                        return Ok((frame, text.len()));
                    }
                    Some(Ok(Message::Close(_))) | None => return Err(host_closed()),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                }
            },
            Self::Relay(connection) => {
                let (kind, id, body) = connection
                    .recv_packet()
                    .await
                    .map_err(|error| relay::describe(&error))?;
                let size = body.len() + 9;
                let frame = match kind {
                    packet::Kind::Delta | packet::Kind::Event => {
                        let event = packet::event(kind, id, &body)
                            .map_err(|error| relay::describe(&error))?;
                        Frame::Event(Box::new(event))
                    }
                    packet::Kind::Error => Frame::Reply {
                        id,
                        result: Err(packet::decode(&body).map_err(|error| relay::describe(&error))?),
                    },
                    _ => Frame::Reply {
                        id,
                        result: Ok(rpc::Body::Relay(kind, body)),
                    },
                };
                Ok((frame, size))
            }
        }
    }

    /// When the host last sent anything, a part of a large answer included.
    fn heard_at(&self) -> Instant {
        match self {
            Self::Direct(direct) => direct.socket.get_ref().heard,
            Self::Relay(connection) => connection.heard_at(),
        }
    }

    /// Closes politely where the link supports it. A relay link just drops.
    async fn close(&mut self, frame: Option<CloseFrame>) {
        if let Self::Direct(direct) = self {
            let _ = direct.socket.close(frame).await;
        }
    }
}

fn host_closed() -> String {
    tr!("主机关闭了连接。", "The host closed the connection.").to_owned()
}

async fn serve(
    route: &Route,
    hello: &HelloParams,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    sink: &impl EventSink,
) -> Outcome {
    let handshake = handshake(route, hello);
    tokio::pin!(handshake);
    let (wire, offers_content) = loop {
        tokio::select! {
            result = &mut handshake => match result {
                Ok((wire, info, device_id, round_trip)) => {
                    let offers_content = info.content_connections;
                    sink.send(NetEvent::Ready { info, device_id }).await;
                    sink.send(NetEvent::Latency { round_trip }).await;
                    break (wire, offers_content);
                }
                Err(HandshakeError::Rejected) => {
                    let Route::Direct { endpoint, session } = route else {
                        return Outcome::CredentialRejected;
                    };
                    return match check_session(endpoint, session).await {
                        SessionCheck::Rejected => Outcome::CredentialRejected,
                        SessionCheck::Forbidden => lost(forbidden(), false),
                        SessionCheck::Valid => lost(
                            tr!("主机拒绝了这次连接的会话。", "The host refused the session for this connection."),
                            false,
                        ),
                        SessionCheck::Failed(reason) => lost(&reason, false),
                    };
                }
                Err(HandshakeError::Failed(reason)) => return lost(&reason, false),
            },
            command = commands.recv() => match command {
                None | Some(Command::Shutdown) => return Outcome::Shutdown,
                Some(Command::Request(Outgoing { id, .. })) => sink.send(NetEvent::Reply { id, result: Err(Failure::NotSent) }).await,
                Some(Command::Reconnect) => {}
            },
        }
    };
    let content = offers_content.then(content::Reads::new);
    let open = async || content::open(route, hello).await;
    exchange(wire, content, open, commands, sink).await
}

/// Runs an open link until it closes or the app stops it, with a second one for `content` that
/// `open` opens. Then every request without an answer fails.
async fn exchange(
    wire: Wire,
    content: Option<(content::Link, content::Reads)>,
    open: impl AsyncFn() -> Result<Wire, HandshakeError>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    sink: &impl EventSink,
) -> Outcome {
    let mut pending = HashMap::new();
    let outcome = match content {
        None => pump(wire, commands, &mut pending, None, sink).await,
        Some((mut link, mut reads)) => {
            let outcome = tokio::select! {
                outcome = pump(wire, commands, &mut pending, Some(&mut link), sink) => outcome,
                never = reads.serve(open, sink) => match never {},
            };
            pending.extend(link.unserved());
            pending.extend(reads.unanswered());
            outcome
        }
    };
    let mut ids: Vec<u64> = pending.into_keys().collect();
    ids.sort_unstable();
    for id in ids {
        sink.send(NetEvent::Reply {
            id,
            result: Err(Failure::Disconnected),
        })
        .await;
    }
    outcome
}

/// What a direct link carries to the host. Nothing tells how far that is, so this goes by the
/// slowest uplink worth waiting for.
#[derive(Default)]
struct Upload {
    /// The request handed over last, and when everything up to it has arrived at the latest.
    last: Option<(u64, Instant)>,
}

impl Upload {
    /// `bytes` of the request `id` were handed over at `now`.
    fn wrote(&mut self, id: u64, bytes: usize, now: Instant) {
        let from = self.last.map_or(now, |(_, until)| until.max(now));
        let until = from + Duration::from_secs_f64(bytes as f64 / UPLOAD_RATE);
        self.last = Some((id, until.min(now + UPLOAD_PATIENCE)));
    }

    /// The host answered the request `id`, so it has read that far.
    fn answered(&mut self, id: u64) {
        self.last.take_if(|(last, _)| *last == id);
    }

    fn under_way(&self, now: Instant) -> bool {
        self.last.is_some_and(|(_, until)| now < until)
    }
}

/// Forwards requests and frames on an open link. Requests without an answer stay in `pending`,
/// except those that cannot have reached the host.
async fn pump(
    mut wire: Wire,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    pending: &mut HashMap<u64, ReplyKind>,
    content: Option<&mut content::Link>,
    sink: &impl EventSink,
) -> Outcome {
    let mut handed = VecDeque::new();
    let outcome = forward(&mut wire, commands, pending, &mut handed, content, sink).await;
    let first = handed.len().saturating_sub(wire.unsent());
    for id in handed.range(first..) {
        if pending.remove(id).is_some() {
            let result = Err(Failure::NotSent);
            sink.send(NetEvent::Reply { id: *id, result }).await;
        }
    }
    outcome
}

/// `handed` gets the IDs of the requests handed over, at least of all that have not gone out.
async fn forward(
    wire: &mut Wire,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    pending: &mut HashMap<u64, ReplyKind>,
    handed: &mut VecDeque<u64>,
    mut content: Option<&mut content::Link>,
    sink: &impl EventSink,
) -> Outcome {
    let mut next_internal = INTERNAL_ID_BASE + 1;
    let mut ping: Option<u64> = None;
    let mut ping_sent = Instant::now();
    let mut deadline = Instant::now() + HEARTBEAT_INTERVAL;
    loop {
        handed.drain(..handed.len().saturating_sub(wire.unsent()));
        let request = tokio::select! {
            command = commands.recv() => match command {
                None | Some(Command::Shutdown) => {
                    wire.close(None).await;
                    return Outcome::Shutdown;
                }
                Some(Command::Request(request)) => match &content {
                    Some(content) if reads_content(&request.method) => content.take(request),
                    _ => Some(request),
                },
                Some(Command::Reconnect) => {
                    if ping.is_none() {
                        deadline = Instant::now();
                    }
                    None
                }
            },
            // The second link could not serve this read, so it goes over this one after all.
            Some(request) = content::returned(&mut content) => Some(request),
            message = wire.recv() => match message {
                Ok((frame,bytes)) => {
                    let event = match frame {
                        Frame::Reply { id, result } => {
                            if Some(id) == ping {
                                ping = None;
                                deadline = Instant::now() + HEARTBEAT_INTERVAL;
                                Some(NetEvent::Latency { round_trip: ping_sent.elapsed() })
                            } else if let Some(kind) = pending.remove(&id) {
                                let result = match result {
                                    Ok(body) => body.decode(kind),
                                    Err(error) => Err(Failure::from(error)),
                                };
                                Some(NetEvent::Reply { id, result })
                            } else {
                                None
                            }
                        }
                        Frame::Event(event) => Some(NetEvent::Event(event)),
                        Frame::SkippedThreadEvent { thread_id, seq } => {
                            Some(NetEvent::SkippedThreadEvent { thread_id, seq })
                        }
                        Frame::Ignored => None,
                    };
                    if let Some(event) = event {
                        let waited = sink.send_frame(event, bytes).await;
                        // The phone paused the receive loop. Do not count that delay
                        // against a heartbeat the host may already have answered.
                        if !waited.is_zero() {
                            deadline += waited;
                            ping_sent += waited;
                        }
                    }
                    None
                }
                Err(reason) => return lost(&reason, true),
            },
            _ = sleep_until(deadline) => {
                // A large message on its way up has its own watch, and the answer to a ping would
                // wait behind it.
                if wire.busy() {
                    deadline = Instant::now() + HEARTBEAT_TIMEOUT;
                    continue;
                }
                if ping.is_some() {
                    // Or it waits behind a large answer that is still arriving. Only a silent link
                    // is lost.
                    deadline = wire.heard_at().max(ping_sent) + HEARTBEAT_TIMEOUT;
                    if deadline > Instant::now() {
                        continue;
                    }
                    wire.close(Some(CloseFrame {
                        code: CloseCode::from(HEARTBEAT_TIMEOUT_CLOSE_CODE),
                        reason: "heartbeat timed out".into(),
                    }))
                    .await;
                    return lost(tr!("主机没有响应。", "The host stopped answering."), true);
                }
                let id = next_internal;
                next_internal += 1;
                ping = Some(id);
                ping_sent = Instant::now();
                if let Err(error) = wire.send(id, "app.ping", &serde_json::json!({})) {
                    return lost(&error, true);
                }
                handed.push_back(id);
                deadline = ping_sent + HEARTBEAT_TIMEOUT;
                None
            }
        };
        let Some(Outgoing { id, kind, method, params }) = request else {
            continue;
        };
        pending.insert(id, kind);
        if let Err(error) = wire.send(id, &method, &params) {
            return lost(&error, true);
        }
        handed.push_back(id);
    }
}

#[path = "net/content.rs"]
mod content;

fn forbidden() -> &'static str {
    tr!(
        "主机没有在这个地址开放已配对设备的访问，请确认电脑上的远程访问已开启。",
        "The host does not accept paired devices at this address. Check that remote access is on."
    )
}

fn lost(reason: &str, was_ready: bool) -> Outcome {
    Outcome::Lost {
        reason: reason.to_owned(),
        was_ready,
    }
}

enum HandshakeError {
    /// `app.hello` refused the session, or the relay peer refused this phone's key.
    Rejected,
    Failed(String),
}

/// Opens the link and completes `app.hello` on it. Also returns the relay device ID on a relay
/// route, and how long the hello took to be answered.
async fn handshake(
    route: &Route,
    hello: &HelloParams,
) -> Result<(Wire, AppInfo, Option<String>, Duration), HandshakeError> {
    match route {
        Route::Direct { endpoint, .. } => {
            let mut wire = open_direct(endpoint).await?;
            let (info, round_trip) = say_hello(&mut wire, hello, false).await?;
            Ok((wire, info, None, round_trip))
        }
        Route::Relay(relay) => {
            let connection =
                arco_relay_client::connect(&relay.target, &relay.key, relay.device_id.as_deref())
                    .await
                    .map_err(|error| {
                        if error.is::<Untrusted>() {
                            HandshakeError::Rejected
                        } else {
                            HandshakeError::Failed(trf!(
                                "无法经中继连接：{}",
                                "Could not connect through the relay: {}",
                                relay::describe(&error)
                            ))
                        }
                    })?;
            let device_id = connection.device_id().to_owned();
            let mut wire = Wire::Relay(Box::new(connection));
            let (info, round_trip) = say_hello(&mut wire, hello, true).await?;
            Ok((wire, info, Some(device_id), round_trip))
        }
    }
}

async fn open_direct(endpoint: &Endpoint) -> Result<Wire, HandshakeError> {
    let failed = |reason: String| HandshakeError::Failed(reason);
    let stream = open(endpoint)
        .await
        .map_err(|error| failed(describe_io(&error)))?;
    let request = endpoint
        .origin
        .ws_url()
        .into_client_request()
        .map_err(|error| failed(error.to_string()))?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let upgrade = timeout(
        CONNECT_TIMEOUT,
        client_async_with_config(request, stream, Some(config)),
    )
    .await
    .map_err(|_| failed(tr!("WebSocket 升级超时。", "The WebSocket upgrade timed out.").into()))?;
    let (socket, _) = upgrade.map_err(|error| match error {
        tungstenite::Error::Http(response) if response.status() == 403 => {
            failed(forbidden().into())
        }
        error => failed(error.to_string()),
    })?;
    Ok(Wire::Direct(Box::new(Direct::new(socket))))
}

/// Sends `app.hello` and checks the answer before anything else uses the link. Also returns how
/// long the answer took, from sending the request to reading the reply.
async fn say_hello(
    wire: &mut Wire,
    hello: &HelloParams,
    relay: bool,
) -> Result<(AppInfo, Duration), HandshakeError> {
    let failed = |reason: String| HandshakeError::Failed(reason);
    let mut params = serde_json::to_value(hello).expect("the hello parameters serialize");
    if relay {
        // The circuit authenticates the device. A local session is forbidden.
        assert!(
            hello.session.is_none(),
            "relay hello cannot carry a direct session"
        );
        params
            .as_object_mut()
            .expect("hello is an object")
            .remove("session");
    }
    let sent = Instant::now();
    wire.send(INTERNAL_ID_BASE, "app.hello", &params)
        .map_err(failed)?;
    let (reply, round_trip) = timeout(HELLO_TIMEOUT, async {
        loop {
            let (frame, _) = wire.recv().await.map_err(|_| {
                failed(
                    tr!(
                        "登录过程中主机关闭了连接。",
                        "The host closed the connection during sign-in."
                    )
                    .into(),
                )
            })?;
            if let Frame::Reply { id, result } = frame
                && id == INTERNAL_ID_BASE
            {
                return Ok((result, sent.elapsed()));
            }
        }
    })
    .await
    .map_err(|_| {
        failed(
            tr!(
                "主机没有及时响应 app.hello。",
                "The host did not answer app.hello in time."
            )
            .into(),
        )
    })??;
    match reply {
        Ok(body) => match body.decode(ReplyKind::Hello) {
            Ok(Reply::Hello(info)) => check_hello(info, relay)
                .map(|info| (info, round_trip))
                .map_err(failed),
            Ok(_) => unreachable!("Hello decodes to Reply::Hello"),
            Err(error) => Err(failed(error.to_string())),
        },
        Err(error) if error.code == ErrorCode::Unauthorized && !relay => {
            Err(HandshakeError::Rejected)
        }
        Err(error) => Err(failed(error.message)),
    }
}

/// Checks every `app.hello` answer, not only the first pairing: the host must see this phone as
/// a paired remote device speaking this protocol, and on the relay it must guard approvals and
/// stops with the relay action checks. Otherwise the connection never reports
/// [`NetEvent::Ready`] and no request is sent on it.
pub fn check_hello(info: AppInfo, relay: bool) -> Result<AppInfo, String> {
    if info.protocol_version != PROTOCOL_VERSION {
        return Err(trf!(
            "主机的协议版本是 {}，本应用是 {PROTOCOL_VERSION}。请更新较旧的一方。",
            "The host speaks protocol version {}, this app version {PROTOCOL_VERSION}. Update the older one.",
            info.protocol_version
        ));
    }
    if !info.remote_client {
        return Err(tr!(
            "主机没有把这次连接当作已配对设备，因此没有发送任何内容。",
            "The host did not treat this connection as a paired device, so nothing was sent."
        )
        .to_owned());
    }
    if relay && !info.relay_actions_v1 {
        return Err(tr!(
            "电脑上的 Arco 不支持中继审批保护，请先更新电脑上的 Arco。",
            "Arco on the computer does not guard relay approvals. Update Arco on the computer first."
        )
        .to_owned());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_relay_channel::{Auth, Handshake, generate_keypair};
    use arco_relay_client::Link;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde_json::{Value, json};

    fn delta(seq: u64, text: &str) -> NetEvent {
        NetEvent::Event(Box::new(ServerEvent::Thread {
            thread_id: "thread".into(),
            seq,
            event: ThreadEvent::TextDelta {
                item_id: "item".into(),
                delta: text.into(),
            },
        }))
    }

    #[tokio::test]
    async fn buffered_events_merge_text_and_wake_for_each_new_batch() {
        let inbox = NetInbox::default();
        assert!(inbox.push(delta(7, "中"), 100).await.0);
        assert!(!inbox.push(delta(8, "🙂"), 100).await.0);
        assert!(!inbox.push(delta(9, ""), 100).await.0);
        assert!(!inbox.push(delta(11, "?"), 100).await.0);
        let reply = NetEvent::Reply {
            id: 4,
            result: Ok(Reply::Empty),
        };
        assert!(!inbox.push(reply, 100).await.0);
        assert!(!inbox.push(delta(12, "!"), 100).await.0);
        let events = inbox.take();
        let [
            NetEvent::TextDeltas(run),
            NetEvent::Event(before),
            NetEvent::Reply { id: 4, .. },
            NetEvent::Event(after),
        ] = events.as_slice()
        else {
            panic!("wrong event order: {events:?}");
        };
        assert_eq!(
            (run.first_seq, run.text.as_str(), run.ends.as_slice()),
            (7, "中🙂", &[3, 7, 7][..])
        );
        assert!(matches!(**before, ServerEvent::Thread { seq: 11, .. }));
        assert!(matches!(**after, ServerEvent::Thread { seq: 12, .. }));
        assert!(inbox.push(delta(13, "."), 100).await.0);
    }

    #[tokio::test]
    async fn buffered_events_wait_for_drain_and_close_unblocks_a_large_frame() {
        let inbox = NetInbox::default();
        let reply = |id| NetEvent::Reply {
            id,
            result: Ok(Reply::Empty),
        };
        for id in 0..INBOX_MAX_EVENTS as u64 {
            assert_eq!(inbox.push(reply(id), 1).await.0, id == 0);
        }
        let next_id = INBOX_MAX_EVENTS as u64;
        let next = inbox.push(reply(next_id), 1);
        tokio::pin!(next);
        std::future::poll_fn(|cx| {
            assert!(next.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        let events = inbox.take();
        assert_eq!(events.len(), INBOX_MAX_EVENTS);
        for (index, event) in events.iter().enumerate() {
            assert!(matches!(event, NetEvent::Reply { id, .. } if *id == index as u64));
        }
        assert!(next.await.0);
        assert!(matches!(inbox.take().as_slice(), [NetEvent::Reply { id, .. }] if *id == next_id));

        assert!(inbox.push(reply(300), INBOX_MAX_BYTES + 1).await.0);
        let next = inbox.push(reply(301), 1);
        tokio::pin!(next);
        std::future::poll_fn(|cx| {
            assert!(next.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        inbox.close();
        assert!(!next.await.0);
        assert!(matches!(
            inbox.take().as_slice(),
            [NetEvent::Reply { id: 300, .. }]
        ));
    }

    #[test]
    fn device_hints_preserve_the_direct_session_and_only_supported_values() {
        for (platform, model, expected_model) in [
            ("ios", Some("iPhone17,1"), Some("iPhone17,1")),
            ("android", Some("  "), None),
            ("windows", None, None),
            ("linux", Some("other"), None),
        ] {
            let hello = client_hello(
                "test".into(),
                platform,
                model.map(str::to_owned),
                Some("session".into()),
            );
            let params = serde_json::to_value(hello).unwrap();
            assert_eq!(params["session"], "session");
            assert_eq!(
                params.get("devicePlatform").and_then(Value::as_str),
                (platform != "linux").then_some(platform)
            );
            assert_eq!(
                params.get("deviceModel").and_then(Value::as_str),
                expected_model
            );
        }
    }

    fn hello(protocol_version: u32, remote_client: bool) -> Value {
        json!({
            "version": "1.1.5",
            "protocolVersion": protocol_version,
            "platform": "windows",
            "hostname": "desk",
            "homeDir": "C:/Users/me",
            "dataDir": "C:/Users/me/.arco",
            "remoteClient": remote_client,
        })
    }

    fn info(value: Value) -> AppInfo {
        serde_json::from_value(value).unwrap()
    }

    /// A WebSocket host on loopback that answers every request with `result`.
    fn fake_host(result: Value) -> std::net::SocketAddr {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let runtime = super::runtime().unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                while let Ok((stream, _)) = listener.accept().await {
                    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
                        continue;
                    };
                    while let Some(Ok(Message::Text(text))) = socket.next().await {
                        let request: Value = serde_json::from_str(text.as_str()).unwrap();
                        let reply = json!({"id": request["id"], "result": result});
                        if socket
                            .send(Message::Text(reply.to_string().into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            });
        });
        address
    }

    /// Connects to a fake host and returns the first `Ready` or `Offline` reason.
    fn first_outcome(result: Value) -> Result<AppInfo, String> {
        let address = fake_host(result);
        let origin = HostOrigin::parse(&format!("http://127.0.0.1:{}", address.port())).unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        let route = Route::Direct {
            endpoint: Endpoint::new(origin),
            session: format!("{}.{}", "a".repeat(32), "b".repeat(64)),
        };
        let connection = Connection::start(route, "test".into(), move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        let outcome = loop {
            match events.recv_timeout(Duration::from_secs(20)).unwrap() {
                NetEvent::Ready { info, device_id } => {
                    assert_eq!(device_id, None, "a direct route names no relay device");
                    break Ok(info);
                }
                NetEvent::Offline { reason, .. } => break Err(reason),
                _ => {}
            }
        };
        connection.shutdown();
        outcome
    }

    /// Both ends of an encrypted relay circuit, as the relay would bridge them: the phone's end
    /// as a [`Wire`] and the host's end to answer on. No TLS bypass and no network.
    pub(super) async fn relay_circuit() -> (Wire, arco_relay_client::Connection) {
        let (host_key, public) = generate_keypair().unwrap();
        let target = Target {
            origin: "https://relay.example.org".into(),
            route: URL_SAFE_NO_PAD.encode([1u8; 24]),
            host_key: public,
        };
        let id = [2; 16];
        let phone_key = generate_keypair().unwrap().0;
        let mut initiator = Handshake::initiator(&target, &phone_key, &id, None).unwrap();
        let first = initiator.write(None).unwrap();
        let (mut responder, message) =
            Handshake::responder(&target, &host_key, &id, None, &first).unwrap();
        responder.read(message).unwrap();
        initiator.read(&responder.write(None).unwrap()).unwrap();
        let (phone_link, host_link) = Link::test_pair().await.unwrap();
        let mut phone = initiator.split().unwrap();
        let mut host = responder.split().unwrap();
        host.verify(&phone.auth(&Auth::Confirm {}).unwrap())
            .unwrap();
        let accepted = Auth::Accepted([3; 16]);
        phone.verify(&host.auth(&accepted).unwrap()).unwrap();
        (
            Wire::Relay(Box::new(arco_relay_client::Connection::new(
                phone_link,
                phone,
                "relay:phone".into(),
            ))),
            arco_relay_client::Connection::new(host_link, host, "relay:phone".into()),
        )
    }

    /// Runs a link whose host offers no second one.
    async fn alone(
        wire: Wire,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        sink: &impl EventSink,
    ) -> Outcome {
        exchange(wire, None, async || unreachable!(), commands, sink).await
    }

    pub(super) async fn next_request(host: &mut arco_relay_client::Connection) -> Value {
        let bytes = timeout(Duration::from_secs(5), host.recv_bytes())
            .await
            .unwrap()
            .unwrap();
        serde_json::to_value(packet::parse_request(&bytes).unwrap()).unwrap()
    }

    pub(super) async fn answer(host: &mut arco_relay_client::Connection, id: u64, result: Value) {
        let mut data = Vec::new();
        packet::write(&mut data, &result).unwrap();
        packet::finish(&mut data, packet::Kind::Reply, id).unwrap();
        host.send_bytes(&data).await.unwrap();
    }

    #[test]
    fn hello_answers_must_name_a_remote_client_of_this_protocol() {
        assert!(check_hello(info(hello(PROTOCOL_VERSION, true)), false).is_ok());
        let local = check_hello(info(hello(PROTOCOL_VERSION, false)), false);
        assert!(local.unwrap_err().contains("已配对设备"));
        let newer = check_hello(info(hello(PROTOCOL_VERSION + 1, true)), false);
        assert!(newer.unwrap_err().contains("协议版本"));
        // On the relay the host must also guard approvals and stops.
        let unguarded = check_hello(info(hello(PROTOCOL_VERSION, true)), true);
        assert!(unguarded.unwrap_err().contains("中继审批保护"));
        let mut guarded = hello(PROTOCOL_VERSION, true);
        guarded["relayActionsV1"] = json!(true);
        assert!(check_hello(info(guarded), true).is_ok());
    }

    #[test]
    fn a_reconnect_stops_before_ready_when_the_host_answers_as_local_or_newer() {
        let info = first_outcome(hello(PROTOCOL_VERSION, true)).unwrap();
        assert!(info.remote_client);
        let local = first_outcome(hello(PROTOCOL_VERSION, false)).unwrap_err();
        assert!(local.contains("已配对设备"), "{local}");
        let newer = first_outcome(hello(PROTOCOL_VERSION + 1, true)).unwrap_err();
        assert!(newer.contains("协议版本"), "{newer}");
    }

    #[tokio::test]
    async fn relay_hello_sends_no_session_and_needs_the_action_guards() {
        for guarded in [true, false] {
            let (mut wire, mut host) = relay_circuit().await;
            let answer = async {
                let request = next_request(&mut host).await;
                assert_eq!(request["method"], "app.hello");
                assert!(request["params"].get("session").is_none(), "{request}");
                assert_eq!(request["params"]["devicePlatform"], "android");
                assert_eq!(request["params"]["deviceModel"], "Pixel 9");
                let mut result = hello(PROTOCOL_VERSION, true);
                result["relayActionsV1"] = json!(guarded);
                answer(&mut host, request["id"].as_u64().unwrap(), result).await;
            };
            let params = client_hello("test".into(), "android", Some("Pixel 9".into()), None);
            let (outcome, ()) = tokio::join!(say_hello(&mut wire, &params, true), answer);
            match outcome {
                Ok((info, round_trip)) => {
                    assert!(guarded && info.relay_actions_v1);
                    assert!(round_trip < Duration::from_secs(5), "{round_trip:?}");
                }
                Err(HandshakeError::Failed(reason)) => {
                    assert!(!guarded && reason.contains("中继审批保护"), "{reason}");
                }
                Err(HandshakeError::Rejected) => panic!("refused, not rejected"),
            }
        }
    }

    #[tokio::test]
    async fn relay_frames_reach_the_session_and_a_lost_circuit_fails_pending_requests() {
        let (wire, mut host) = relay_circuit().await;
        let (commands, mut receiver) = mpsc::unbounded_channel();
        let (sender, events) = std::sync::mpsc::channel();
        let sink = move |event: NetEvent| {
            let _ = sender.send(event);
        };
        commands
            .send(Command::Request(Outgoing {
                id: 6,
                kind: ReplyKind::ThreadsList,
                method: "threads.active".into(),
                params: json!({}),
            }))
            .unwrap();
        commands
            .send(Command::Request(Outgoing {
                id: 7,
                kind: ReplyKind::ThreadsList,
                method: "threads.list".into(),
                params: json!({}),
            }))
            .unwrap();
        commands
            .send(Command::Request(Outgoing {
                id: 8,
                kind: ReplyKind::Empty,
                method: "app.presence".into(),
                params: json!({"visible": true}),
            }))
            .unwrap();
        let host_side = async {
            let active = next_request(&mut host).await;
            assert_eq!(active["method"], "threads.active");
            answer(
                &mut host,
                6,
                json!({"threads":[{
                "id":"test:1","nativeId":"1","agentId":"test","title":"Ready","updatedAt":10,
                "source":"desktop","status":"awaiting_input","live":true,"resumable":true,
                "childCount":0,"archived":false
            }],"nextCursor":null}),
            )
            .await;
            let first = next_request(&mut host).await;
            assert_eq!(first["id"], 7);
            let mut data = Vec::new();
            packet::write_event(&mut data, &ServerEvent::AppResync {}).unwrap();
            host.send_bytes(&data).await.unwrap();
            data.clear();
            packet::write_catalog(
                &mut data,
                &arco_proto::rpc::ThreadsListResult {
                    threads: vec![],
                    next_cursor: Some("next".into()),
                },
                7,
            )
            .unwrap();
            host.send_bytes(&data).await.unwrap();
            let second = next_request(&mut host).await;
            assert_eq!(second["method"], "app.presence");
            // The circuit drops before request 8 is answered.
            drop(host);
        };
        let (outcome, ()) = tokio::join!(alone(wire, &mut receiver, &sink), host_side);
        assert!(matches!(
            outcome,
            Outcome::Lost {
                was_ready: true,
                ..
            }
        ));
        let events: Vec<NetEvent> = events.try_iter().collect();
        assert!(
            matches!(
                events.as_slice(),
                [
                    NetEvent::Reply { id: 6, result: Ok(Reply::ThreadsList(active)) },
                    NetEvent::Event(event),
                    NetEvent::Reply { id: 7, result: Ok(Reply::ThreadsList(page)) },
                    NetEvent::Reply { id: 8, result: Err(Failure::Disconnected) },
                ] if active.threads.len() == 1
                    && active.threads[0].status == arco_proto::ThreadStatus::AwaitingInput
                    && matches!(**event, ServerEvent::AppResync {})
                    && page.next_cursor.as_deref()==Some("next")
            ),
            "{events:?}"
        );
    }

    /// A picture on a slow link holds back the answer to a ping. The phone once took that for a
    /// dead link, cut its own upload off after five seconds, and began again.
    #[test]
    fn an_upload_on_its_way_is_not_taken_for_silence() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut upload = Upload::default();
        assert!(!upload.under_way(at(0)));
        // 400 KiB take 50 s at the edge of a mobile network.
        upload.wrote(1, 400 * 1024, at(0));
        assert!(upload.under_way(at(49)) && !upload.under_way(at(51)));
        // The next message waits behind the first one.
        upload.wrote(2, 80 * 1024, at(20));
        assert!(upload.under_way(at(59)) && !upload.under_way(at(61)));
        // Only the answer to what was handed over last tells that all of it arrived.
        upload.answered(1);
        assert!(upload.under_way(at(30)));
        upload.answered(2);
        assert!(!upload.under_way(at(30)));
        // However large, no message is waited for longer than this.
        upload.wrote(3, 20 * 1024 * 1024, at(40));
        assert!(upload.under_way(at(159)) && !upload.under_way(at(161)));
    }

    /// Both ends of a direct link, without a network.
    async fn direct_link() -> (Wire, WebSocketStream<TcpStream>) {
        use tokio_tungstenite::tungstenite::protocol::Role;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (near, far) = tokio::join!(
            TcpStream::connect(listener.local_addr().unwrap()),
            listener.accept()
        );
        let near = Stream::new(super::Link::Plain(near.unwrap()));
        let near = WebSocketStream::from_raw_socket(near, Role::Client, None).await;
        let far = WebSocketStream::from_raw_socket(far.unwrap().0, Role::Server, None).await;
        (Wire::Direct(Box::new(Direct::new(near))), far)
    }

    /// While a picture goes up, what the host says arrives, and it says it at once.
    #[tokio::test]
    async fn events_arrive_while_a_picture_goes_up() {
        let picture = "A".repeat(8 * 1024 * 1024);
        for relayed in [false, true] {
            let (commands, mut receiver) = mpsc::unbounded_channel();
            let (sender, mut events) = mpsc::unbounded_channel();
            let sink = move |event: NetEvent| {
                let _ = sender.send(event);
            };
            commands
                .send(Command::Request(Outgoing {
                    id: 5,
                    kind: ReplyKind::Empty,
                    method: "threads.send".into(),
                    params: json!({ "content": picture }),
                }))
                .unwrap();
            let mut heard = async || {
                timeout(Duration::from_secs(5), events.recv())
                    .await
                    .expect("the phone hears it")
                    .unwrap()
            };
            let whole = |request: &Value| {
                assert_eq!(request["id"], 5);
                assert_eq!(request["params"]["content"].as_str(), Some(picture.as_str()));
            };
            // The host reads nothing of the request before the phone has heard its event.
            let mut phone = async |wire| alone(wire, &mut receiver, &sink).await;
            let host = async |event: NetEvent| {
                assert!(matches!(event, NetEvent::Event(_)), "{event:?}");
            };
            let outcome = if relayed {
                let (wire, mut far) = relay_circuit().await;
                let mut event = Vec::new();
                packet::write_event(&mut event, &ServerEvent::AppResync {}).unwrap();
                tokio::join!(phone(wire), async {
                    far.send_bytes(&event).await.unwrap();
                    host(heard().await).await;
                    whole(&next_request(&mut far).await);
                    answer(&mut far, 5, json!({})).await;
                    assert!(matches!(heard().await, NetEvent::Reply { id: 5, result: Ok(_) }));
                    drop(far);
                })
                .0
            } else {
                let (wire, mut far) = direct_link().await;
                tokio::join!(phone(wire), async {
                    let event = r#"{"event":"app.resync","data":{}}"#;
                    far.send(Message::text(event)).await.unwrap();
                    host(heard().await).await;
                    let request = far.next().await.unwrap().unwrap().into_text().unwrap();
                    whole(&serde_json::from_str(&request).unwrap());
                    far.send(Message::text(r#"{"id":5,"result":{}}"#)).await.unwrap();
                    assert!(matches!(heard().await, NetEvent::Reply { id: 5, result: Ok(_) }));
                    drop(far);
                })
                .0
            };
            assert!(matches!(outcome, Outcome::Lost { was_ready: true, .. }));
        }
    }

    /// A link that breaks while a message goes up never delivered it: the host reads whole
    /// messages only. Requests that went up before it may have been acted on.
    #[tokio::test]
    async fn a_message_the_link_broke_under_was_not_sent() {
        let (wire, mut host) = relay_circuit().await;
        let (commands, mut receiver) = mpsc::unbounded_channel();
        let (sender, events) = std::sync::mpsc::channel();
        let sink = move |event: NetEvent| {
            let _ = sender.send(event);
        };
        let request = |id, method: &str, params| {
            Command::Request(Outgoing {
                id,
                kind: ReplyKind::Empty,
                method: method.into(),
                params,
            })
        };
        commands
            .send(request(1, "app.presence", json!({"visible": true})))
            .unwrap();
        let picture = "A".repeat(24 * 1024 * 1024);
        commands
            .send(request(2, "threads.send", json!({ "content": picture })))
            .unwrap();
        let host_side = async {
            assert_eq!(next_request(&mut host).await["id"], 1);
            // The host goes away with the picture still on its way.
            drop(host);
        };
        let (outcome, ()) = tokio::join!(alone(wire, &mut receiver, &sink), host_side);
        assert!(matches!(outcome, Outcome::Lost { was_ready: true, .. }));
        let events: Vec<NetEvent> = events.try_iter().collect();
        assert!(
            matches!(
                events.as_slice(),
                [
                    NetEvent::Reply { id: 2, result: Err(Failure::NotSent) },
                    NetEvent::Reply { id: 1, result: Err(Failure::Disconnected) },
                ]
            ),
            "{events:?}"
        );
    }

    #[tokio::test]
    async fn a_heartbeat_answer_reports_the_round_trip_and_no_reply() {
        let (wire, mut host) = relay_circuit().await;
        let (commands, mut receiver) = mpsc::unbounded_channel();
        let (sender, events) = std::sync::mpsc::channel();
        let sink = move |event: NetEvent| {
            let _ = sender.send(event);
        };
        // Back in the foreground, the app confirms the link with a heartbeat at once.
        commands.send(Command::Reconnect).unwrap();
        let host_side = async {
            let ping = next_request(&mut host).await;
            assert_eq!(ping["method"], "app.ping");
            assert!(ping["id"].as_u64().unwrap() > INTERNAL_ID_BASE, "{ping}");
            answer(&mut host, ping["id"].as_u64().unwrap(), json!({})).await;
            drop(host);
        };
        let (outcome, ()) = tokio::join!(alone(wire, &mut receiver, &sink), host_side);
        assert!(matches!(
            outcome,
            Outcome::Lost {
                was_ready: true,
                ..
            }
        ));
        let events: Vec<NetEvent> = events.try_iter().collect();
        assert!(
            matches!(
                events.as_slice(),
                [NetEvent::Latency { round_trip }] if *round_trip < Duration::from_secs(5)
            ),
            "{events:?}"
        );
    }

    #[test]
    fn backoff_grows_to_ten_seconds_with_jitter() {
        for _ in 0..32 {
            let first = backoff(0);
            assert!(first >= Duration::from_millis(375) && first <= Duration::from_millis(625));
            let late = backoff(30);
            assert!(late >= Duration::from_millis(7500) && late <= Duration::from_millis(12500));
        }
    }
}
