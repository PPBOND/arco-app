//! Network I/O for one host: TLS, the authentication calls, the RPC WebSocket and the relay.
//!
//! Every connection runs on its own thread with a single-threaded Tokio runtime, so a slow host
//! never blocks the UI and two hosts never share a socket. The thread owns reconnection: it
//! retries with jittered backoff, completes `app.hello` before reporting [`NetEvent::Ready`],
//! sends `app.ping` heartbeats like the web client, reports how long the hello and each
//! heartbeat took to be answered, and decodes replies with the [`ReplyKind`] the session
//! registered. A [`Route`] reaches the host directly with a session from pairing, or
//! through an Arco relay with this phone's key; both carry the same RPC frames.

use std::{
    collections::HashMap,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, OnceLock},
    task::{Context, Poll},
    thread::JoinHandle,
    time::Duration,
};

use arco_proto::{
    PROTOCOL_VERSION,
    rpc::{AppInfo, AuthSession, ErrorCode, HelloParams, ServerEvent},
};
use arco_relay_client::{Target, Untrusted};
use futures_util::{SinkExt, StreamExt};
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    sync::mpsc,
    time::{Instant, sleep, sleep_until, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        self, Message, Utf8Bytes,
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
    tr, trf,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
const HEARTBEAT_TIMEOUT_CLOSE_CODE: u16 = 4000;
const MAX_BACKOFF: Duration = Duration::from_secs(10);
/// The host accepts frames up to 32 MiB; a history page can come close.
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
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

enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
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
            return Ok(Stream::Plain(tcp));
        }
        let host = endpoint.origin.host().trim_matches(['[', ']']).to_owned();
        let name = ServerName::try_from(host)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let tls = TlsConnector::from(endpoint.tls.clone())
            .connect(name, tcp)
            .await?;
        Ok(Stream::Tls(Box::new(tls)))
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

enum Command {
    Request {
        id: u64,
        kind: ReplyKind,
        text: String,
    },
    /// Skip the remaining backoff, or confirm an open socket with a heartbeat.
    Reconnect,
    Shutdown,
}

/// A running connection thread. Dropping it stops the thread without waiting for it.
pub struct Connection {
    commands: mpsc::UnboundedSender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Connection {
    /// Starts connecting. `sink` runs on the connection thread for every [`NetEvent`].
    pub fn start(
        route: Route,
        client_name: String,
        sink: impl Fn(NetEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let (commands, receiver) = mpsc::unbounded_channel();
        let runtime = runtime()?;
        let thread = std::thread::Builder::new()
            .name("arco-host".into())
            .spawn(move || {
                runtime.block_on(run(route, client_name, receiver, &sink));
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }

    /// Queues one request. Returns `false` once the thread has stopped; the caller then treats
    /// the request as not sent.
    pub fn request(&self, id: u64, kind: ReplyKind, text: String) -> bool {
        self.commands
            .send(Command::Request { id, kind, text })
            .is_ok()
    }

    /// Retries immediately, for example when the app returns to the foreground.
    pub fn reconnect_now(&self) {
        let _ = self.commands.send(Command::Reconnect);
    }

    /// Stops the thread and waits for it, at most for one connect timeout.
    pub fn shutdown(mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
    }
}

enum Outcome {
    Shutdown,
    CredentialRejected,
    Lost { reason: String, was_ready: bool },
}

async fn run(
    route: Route,
    client_name: String,
    mut commands: mpsc::UnboundedReceiver<Command>,
    sink: &(impl Fn(NetEvent) + Send),
) {
    let mut attempt: u32 = 0;
    loop {
        sink(NetEvent::Connecting { attempt });
        let outcome = serve(&route, &client_name, &mut commands, sink).await;
        match outcome {
            Outcome::Shutdown => return,
            Outcome::CredentialRejected => {
                sink(NetEvent::CredentialRejected);
                while let Some(command) = commands.recv().await {
                    match command {
                        Command::Request { id, .. } => sink(NetEvent::Reply {
                            id,
                            result: Err(Failure::NotSent),
                        }),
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
                sink(NetEvent::Offline {
                    reason,
                    retry_in: delay,
                });
                let wake = sleep(delay);
                tokio::pin!(wake);
                loop {
                    tokio::select! {
                        _ = &mut wake => break,
                        command = commands.recv() => match command {
                            None | Some(Command::Shutdown) => return,
                            Some(Command::Request { id, .. }) => sink(NetEvent::Reply { id, result: Err(Failure::NotSent) }),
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

/// The open link of either route. Both carry whole JSON text frames.
enum Wire {
    Direct(Box<Socket>),
    Relay(Box<arco_relay_client::Connection>),
}

/// One text frame from the host.
enum Text {
    Direct(Utf8Bytes),
    Relay(String),
}

impl Text {
    fn as_str(&self) -> &str {
        match self {
            Self::Direct(text) => text.as_str(),
            Self::Relay(text) => text,
        }
    }
}

impl Wire {
    async fn send(&mut self, text: String) -> Result<(), String> {
        match self {
            Self::Direct(socket) => socket
                .send(Message::Text(text.into()))
                .await
                .map_err(|error| error.to_string()),
            Self::Relay(connection) => connection
                .send(&text)
                .await
                .map_err(|error| relay::describe(&error)),
        }
    }

    /// The next text frame, or why the link closed. Cancel-safe: both links keep partial frames
    /// in their own state.
    async fn recv(&mut self) -> Result<Text, String> {
        match self {
            Self::Direct(socket) => loop {
                match socket.next().await {
                    Some(Ok(Message::Text(text))) => return Ok(Text::Direct(text)),
                    Some(Ok(Message::Close(_))) | None => return Err(host_closed()),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                }
            },
            Self::Relay(connection) => connection
                .recv()
                .await
                .map(Text::Relay)
                .map_err(|error| relay::describe(&error)),
        }
    }

    /// Closes politely where the link supports it. A relay link just drops.
    async fn close(&mut self, frame: Option<CloseFrame>) {
        if let Self::Direct(socket) = self {
            let _ = socket.close(frame).await;
        }
    }
}

fn host_closed() -> String {
    tr!("主机关闭了连接。", "The host closed the connection.").to_owned()
}

async fn serve(
    route: &Route,
    client_name: &str,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    sink: &(impl Fn(NetEvent) + Send),
) -> Outcome {
    let handshake = handshake(route, client_name);
    tokio::pin!(handshake);
    let wire = loop {
        tokio::select! {
            result = &mut handshake => match result {
                Ok((wire, info, device_id, round_trip)) => {
                    sink(NetEvent::Ready { info, device_id });
                    sink(NetEvent::Latency { round_trip });
                    break wire;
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
                Some(Command::Request { id, .. }) => sink(NetEvent::Reply { id, result: Err(Failure::NotSent) }),
                Some(Command::Reconnect) => {}
            },
        }
    };
    pump(wire, commands, sink).await
}

/// Forwards requests and frames on an open link until it closes or the app stops it.
async fn pump(
    mut wire: Wire,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    sink: &(impl Fn(NetEvent) + Send),
) -> Outcome {
    let mut pending: HashMap<u64, ReplyKind> = HashMap::new();
    let fail_pending = |pending: &mut HashMap<u64, ReplyKind>| {
        let mut ids: Vec<u64> = pending.drain().map(|(id, _)| id).collect();
        ids.sort_unstable();
        for id in ids {
            sink(NetEvent::Reply {
                id,
                result: Err(Failure::Disconnected),
            });
        }
    };
    let mut next_internal = INTERNAL_ID_BASE + 1;
    let mut ping: Option<u64> = None;
    let mut ping_sent = Instant::now();
    let mut deadline = Instant::now() + HEARTBEAT_INTERVAL;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Command::Shutdown) => {
                    wire.close(None).await;
                    fail_pending(&mut pending);
                    return Outcome::Shutdown;
                }
                Some(Command::Request { id, kind, text }) => {
                    pending.insert(id, kind);
                    if let Err(error) = wire.send(text).await {
                        fail_pending(&mut pending);
                        return lost(&error, true);
                    }
                }
                Some(Command::Reconnect) => {
                    if ping.is_none() {
                        deadline = Instant::now();
                    }
                }
            },
            message = wire.recv() => match message {
                Ok(text) => {
                    match rpc::parse_frame(text.as_str()) {
                        Ok(Frame::Reply { id, result }) => {
                            if Some(id) == ping {
                                ping = None;
                                deadline = Instant::now() + HEARTBEAT_INTERVAL;
                                sink(NetEvent::Latency { round_trip: ping_sent.elapsed() });
                            } else if let Some(kind) = pending.remove(&id) {
                                let result = match result {
                                    Ok(raw) => rpc::decode(kind, raw.as_deref()),
                                    Err(error) => Err(Failure::from(error)),
                                };
                                sink(NetEvent::Reply { id, result });
                            }
                        }
                        Ok(Frame::Event(event)) => sink(NetEvent::Event(event)),
                        Ok(Frame::SkippedThreadEvent { thread_id, seq }) => {
                            sink(NetEvent::SkippedThreadEvent { thread_id, seq });
                        }
                        Ok(Frame::Ignored) | Err(_) => {}
                    }
                }
                Err(reason) => {
                    fail_pending(&mut pending);
                    return lost(&reason, true);
                }
            },
            _ = sleep_until(deadline) => {
                if ping.is_some() {
                    wire.close(Some(CloseFrame {
                        code: CloseCode::from(HEARTBEAT_TIMEOUT_CLOSE_CODE),
                        reason: "heartbeat timed out".into(),
                    }))
                    .await;
                    fail_pending(&mut pending);
                    return lost(tr!("主机没有响应。", "The host stopped answering."), true);
                }
                let id = next_internal;
                next_internal += 1;
                ping = Some(id);
                ping_sent = Instant::now();
                deadline = ping_sent + HEARTBEAT_TIMEOUT;
                let text = rpc::request_text(id, "app.ping", &serde_json::json!({}));
                if let Err(error) = wire.send(text).await {
                    fail_pending(&mut pending);
                    return lost(&error, true);
                }
            }
        }
    }
}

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
    client_name: &str,
) -> Result<(Wire, AppInfo, Option<String>, Duration), HandshakeError> {
    match route {
        Route::Direct { endpoint, session } => {
            let mut wire = open_direct(endpoint).await?;
            let hello = HelloParams {
                client_name: client_name.to_owned(),
                protocol_version: PROTOCOL_VERSION,
                session: Some(session.clone()),
            };
            let (info, round_trip) = say_hello(&mut wire, &hello, false).await?;
            Ok((wire, info, None, round_trip))
        }
        Route::Relay(relay) => {
            let connection = arco_relay_client::connect(
                &relay.target,
                &relay.key,
                relay.device_id.as_deref(),
            )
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
            // The relay channel authenticates the device: the hello carries no session field.
            let hello = serde_json::json!({
                "clientName": client_name,
                "protocolVersion": PROTOCOL_VERSION,
            });
            let (info, round_trip) = say_hello(&mut wire, &hello, true).await?;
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
    Ok(Wire::Direct(Box::new(socket)))
}

/// Sends `app.hello` and checks the answer before anything else uses the link. Also returns how
/// long the answer took, from sending the request to reading the reply.
async fn say_hello(
    wire: &mut Wire,
    hello: &impl serde::Serialize,
    relay: bool,
) -> Result<(AppInfo, Duration), HandshakeError> {
    let failed = |reason: String| HandshakeError::Failed(reason);
    let text = rpc::request_text(INTERNAL_ID_BASE, "app.hello", hello);
    let sent = Instant::now();
    wire.send(text).await.map_err(failed)?;
    let (reply, round_trip) = timeout(HELLO_TIMEOUT, async {
        loop {
            let text = wire.recv().await.map_err(|_| {
                failed(
                    tr!(
                        "登录过程中主机关闭了连接。",
                        "The host closed the connection during sign-in."
                    )
                    .into(),
                )
            })?;
            if let Ok(Frame::Reply { id, result }) = rpc::parse_frame(text.as_str())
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
        Ok(raw) => match rpc::decode(ReplyKind::Hello, raw.as_deref()) {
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
    async fn relay_circuit() -> (Wire, arco_relay_client::Connection) {
        let (host_key, public) = generate_keypair().unwrap();
        let target = Target {
            origin: "https://relay.example.org".into(),
            route: URL_SAFE_NO_PAD.encode([1u8; 24]),
            host_key: public,
        };
        let id = URL_SAFE_NO_PAD.encode([2u8; 16]);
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
        host.verify(&phone.auth(&Auth::Confirm {}).unwrap()).unwrap();
        let accepted = Auth::Accepted {
            device_id: "relay:phone".into(),
            parent_id: id,
        };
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

    async fn next_request(host: &mut arco_relay_client::Connection) -> Value {
        let text = timeout(Duration::from_secs(5), host.recv())
            .await
            .unwrap()
            .unwrap();
        serde_json::from_str(&text).unwrap()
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
                let mut result = hello(PROTOCOL_VERSION, true);
                result["relayActionsV1"] = json!(guarded);
                host.send(&json!({"id": request["id"], "result": result}).to_string())
                    .await
                    .unwrap();
            };
            let params = json!({"clientName": "test", "protocolVersion": PROTOCOL_VERSION});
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
        let text = rpc::request_text(7, "threads.list", &json!({}));
        commands
            .send(Command::Request {
                id: 7,
                kind: ReplyKind::Empty,
                text,
            })
            .unwrap();
        commands
            .send(Command::Request {
                id: 8,
                kind: ReplyKind::Empty,
                text: rpc::request_text(8, "app.presence", &json!({"visible": true})),
            })
            .unwrap();
        let host_side = async {
            let first = next_request(&mut host).await;
            assert_eq!(first["id"], 7);
            host.send(&json!({"event": "app.resync", "data": {}}).to_string())
                .await
                .unwrap();
            host.send(&json!({"id": 7, "result": {}}).to_string())
                .await
                .unwrap();
            let second = next_request(&mut host).await;
            assert_eq!(second["method"], "app.presence");
            // The circuit drops before request 8 is answered.
            drop(host);
        };
        let (outcome, ()) = tokio::join!(pump(wire, &mut receiver, &sink), host_side);
        assert!(matches!(outcome, Outcome::Lost { was_ready: true, .. }));
        let events: Vec<NetEvent> = events.try_iter().collect();
        assert!(matches!(
            events.as_slice(),
            [
                NetEvent::Event(event),
                NetEvent::Reply { id: 7, result: Ok(Reply::Empty) },
                NetEvent::Reply { id: 8, result: Err(Failure::Disconnected) },
            ] if matches!(**event, ServerEvent::AppResync {})
        ), "{events:?}");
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
            host.send(&json!({"id": ping["id"], "result": {}}).to_string())
                .await
                .unwrap();
            drop(host);
        };
        let (outcome, ()) = tokio::join!(pump(wire, &mut receiver, &sink), host_side);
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
