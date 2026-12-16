//! Network I/O for one host: TLS, the authentication calls and the RPC WebSocket.
//!
//! Every connection runs on its own thread with a single-threaded Tokio runtime, so a slow host
//! never blocks the UI and two hosts never share a socket. The thread owns reconnection: it
//! retries with jittered backoff, completes `app.hello` before reporting [`NetEvent::Ready`],
//! sends `app.ping` heartbeats like the web client, and decodes replies with the [`ReplyKind`]
//! the session registered.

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
        self, Message,
        client::IntoClientRequest,
        protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
    },
};

use crate::{
    http,
    pairing::{self, HostOrigin, PairFailure, PairRequest},
    rpc::{self, Failure, Frame, Reply, ReplyKind},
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

/// How to reach one host.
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
        Ok(response) => SessionCheck::Failed(format!("HTTP {}", response.status)),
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
    /// The host no longer accepts this device's credential. The thread stops retrying.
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
        endpoint: Endpoint,
        session: String,
        client_name: String,
        sink: impl Fn(NetEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let (commands, receiver) = mpsc::unbounded_channel();
        let runtime = runtime()?;
        let thread = std::thread::Builder::new()
            .name("arco-host".into())
            .spawn(move || {
                runtime.block_on(run(endpoint, session, client_name, receiver, &sink));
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
    endpoint: Endpoint,
    session: String,
    client_name: String,
    mut commands: mpsc::UnboundedReceiver<Command>,
    sink: &(impl Fn(NetEvent) + Send),
) {
    let mut attempt: u32 = 0;
    loop {
        sink(NetEvent::Connecting { attempt });
        let outcome = serve(&endpoint, &session, &client_name, &mut commands, sink).await;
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

async fn serve(
    endpoint: &Endpoint,
    session: &str,
    client_name: &str,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    sink: &(impl Fn(NetEvent) + Send),
) -> Outcome {
    let handshake = handshake(endpoint, session, client_name);
    tokio::pin!(handshake);
    let mut socket = loop {
        tokio::select! {
            result = &mut handshake => match result {
                Ok((socket, info)) => {
                    sink(NetEvent::Ready { info });
                    break socket;
                }
                Err(HandshakeError::Rejected) => {
                    return match check_session(endpoint, session).await {
                        SessionCheck::Rejected => Outcome::CredentialRejected,
                        SessionCheck::Forbidden => lost(FORBIDDEN, false),
                        SessionCheck::Valid => lost("The host refused the session for this connection.", false),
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
    let mut deadline = Instant::now() + HEARTBEAT_INTERVAL;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Command::Shutdown) => {
                    let _ = socket.close(None).await;
                    fail_pending(&mut pending);
                    return Outcome::Shutdown;
                }
                Some(Command::Request { id, kind, text }) => {
                    pending.insert(id, kind);
                    if let Err(error) = socket.send(Message::Text(text.into())).await {
                        fail_pending(&mut pending);
                        return lost(&error.to_string(), true);
                    }
                }
                Some(Command::Reconnect) => {
                    if ping.is_none() {
                        deadline = Instant::now();
                    }
                }
            },
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    match rpc::parse_frame(text.as_str()) {
                        Ok(Frame::Reply { id, result }) => {
                            if Some(id) == ping {
                                ping = None;
                                deadline = Instant::now() + HEARTBEAT_INTERVAL;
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
                Some(Ok(Message::Close(_))) | None => {
                    fail_pending(&mut pending);
                    return lost("The host closed the connection.", true);
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    fail_pending(&mut pending);
                    return lost(&error.to_string(), true);
                }
            },
            _ = sleep_until(deadline) => {
                if ping.is_some() {
                    let _ = socket
                        .close(Some(CloseFrame {
                            code: CloseCode::from(HEARTBEAT_TIMEOUT_CLOSE_CODE),
                            reason: "heartbeat timed out".into(),
                        }))
                        .await;
                    fail_pending(&mut pending);
                    return lost("The host stopped answering.", true);
                }
                let id = next_internal;
                next_internal += 1;
                ping = Some(id);
                deadline = Instant::now() + HEARTBEAT_TIMEOUT;
                let text = rpc::request_text(id, "app.ping", &serde_json::json!({}));
                if let Err(error) = socket.send(Message::Text(text.into())).await {
                    fail_pending(&mut pending);
                    return lost(&error.to_string(), true);
                }
            }
        }
    }
}

const FORBIDDEN: &str =
    "The host does not accept paired devices at this address. Check that remote access is on.";

fn lost(reason: &str, was_ready: bool) -> Outcome {
    Outcome::Lost {
        reason: reason.to_owned(),
        was_ready,
    }
}

enum HandshakeError {
    /// `app.hello` refused the session.
    Rejected,
    Failed(String),
}

async fn handshake(
    endpoint: &Endpoint,
    session: &str,
    client_name: &str,
) -> Result<(Socket, AppInfo), HandshakeError> {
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
    .map_err(|_| failed("The WebSocket upgrade timed out.".into()))?;
    let (mut socket, _) = upgrade.map_err(|error| match error {
        tungstenite::Error::Http(response) if response.status() == 403 => failed(FORBIDDEN.into()),
        error => failed(error.to_string()),
    })?;
    let hello = HelloParams {
        client_name: client_name.to_owned(),
        protocol_version: PROTOCOL_VERSION,
        session: Some(session.to_owned()),
    };
    let text = rpc::request_text(INTERNAL_ID_BASE, "app.hello", &hello);
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(|error| failed(error.to_string()))?;
    let reply = timeout(HELLO_TIMEOUT, async {
        while let Some(message) = socket.next().await {
            let message = message.map_err(|error| failed(error.to_string()))?;
            let Message::Text(text) = message else {
                continue;
            };
            if let Ok(Frame::Reply { id, result }) = rpc::parse_frame(text.as_str())
                && id == INTERNAL_ID_BASE
            {
                return Ok(result);
            }
        }
        Err(failed(
            "The host closed the connection during sign-in.".into(),
        ))
    })
    .await
    .map_err(|_| failed("The host did not answer app.hello in time.".into()))??;
    match reply {
        Ok(raw) => match rpc::decode(ReplyKind::Hello, raw.as_deref()) {
            Ok(Reply::Hello(info)) => check_hello(info).map(|info| (socket, info)).map_err(failed),
            Ok(_) => unreachable!("Hello decodes to Reply::Hello"),
            Err(error) => Err(failed(error.to_string())),
        },
        Err(error) if error.code == ErrorCode::Unauthorized => Err(HandshakeError::Rejected),
        Err(error) => Err(failed(error.message)),
    }
}

/// Checks every `app.hello` answer, not only the first pairing: the host must see this phone as
/// a paired remote device speaking this protocol. Otherwise the connection never reports
/// [`NetEvent::Ready`] and no request is sent on it.
pub fn check_hello(info: AppInfo) -> Result<AppInfo, String> {
    if info.protocol_version != PROTOCOL_VERSION {
        return Err(format!(
            "The host speaks protocol version {}, this app version {PROTOCOL_VERSION}. Update the older one.",
            info.protocol_version
        ));
    }
    if !info.remote_client {
        return Err(
            "The host did not treat this connection as a paired device, so nothing was sent."
                .to_owned(),
        );
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn hello(protocol_version: u32, remote_client: bool) -> Value {
        json!({
            "version": "1.1.3",
            "protocolVersion": protocol_version,
            "platform": "windows",
            "hostname": "desk",
            "homeDir": "C:/Users/me",
            "dataDir": "C:/Users/me/.arco",
            "remoteClient": remote_client,
        })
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
        let connection = Connection::start(
            Endpoint::new(origin),
            format!("{}.{}", "a".repeat(32), "b".repeat(64)),
            "test".into(),
            move |event| {
                let _ = sender.send(event);
            },
        )
        .unwrap();
        let outcome = loop {
            match events.recv_timeout(Duration::from_secs(20)).unwrap() {
                NetEvent::Ready { info } => break Ok(info),
                NetEvent::Offline { reason, .. } => break Err(reason),
                _ => {}
            }
        };
        connection.shutdown();
        outcome
    }

    #[test]
    fn hello_answers_must_name_a_remote_client_of_this_protocol() {
        assert!(check_hello(serde_json::from_value(hello(PROTOCOL_VERSION, true)).unwrap()).is_ok());
        let local = check_hello(serde_json::from_value(hello(PROTOCOL_VERSION, false)).unwrap());
        assert!(local.unwrap_err().contains("paired device"));
        let newer = check_hello(serde_json::from_value(hello(PROTOCOL_VERSION + 1, true)).unwrap());
        assert!(newer.unwrap_err().contains("protocol version"));
    }

    #[test]
    fn a_reconnect_stops_before_ready_when_the_host_answers_as_local_or_newer() {
        let info = first_outcome(hello(PROTOCOL_VERSION, true)).unwrap();
        assert!(info.remote_client);
        let local = first_outcome(hello(PROTOCOL_VERSION, false)).unwrap_err();
        assert!(local.contains("paired device"), "{local}");
        let newer = first_outcome(hello(PROTOCOL_VERSION + 1, true)).unwrap_err();
        assert!(newer.contains("protocol version"), "{newer}");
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
