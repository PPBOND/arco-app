//! Development helper: pairs a desktop build of Arco Mobile with a local Arco core.
//!
//! It plays the host user (signs in with the core's local token, turns on local network access
//! and creates a pairing code), then pairs exactly as the app does and stores the credential in
//! the platform secret store under `<data-dir>`. Start the app with `ARCO_MOBILE_HOME=<data-dir>`
//! and it connects to that host. Never point it at a real Arco data directory.
//!
//! ```text
//! cargo run -p arco-mobile --example dev_seed -- http://127.0.0.1:<port>/#token=<token> <data-dir>
//! cargo run -p arco-mobile --example dev_seed -- http://127.0.0.1:<port>/#token=<token> --link-only
//! ```

use std::path::PathBuf;

use arco_mobile_core::{
    hosts::{HostBook, HostRecord},
    http,
    net::{self, Endpoint},
    now_ms, pairing, random,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{client_async, tungstenite::Message};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(url), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: dev_seed http://127.0.0.1:<port>/#token=<token> <data-dir>");
        std::process::exit(2);
    };
    let rest = url
        .strip_prefix("http://127.0.0.1:")
        .expect("a local core URL");
    let (port, token) = rest.split_once("/#token=").expect("a launch token");
    let port: u16 = port.parse().expect("a port");
    let link = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(pairing_link(port, token));
    if dir == "--link-only" {
        // Print a fresh pairing link for typing into the app's pairing form.
        println!("{link}");
        return;
    }
    let link = pairing::parse_link(&link).expect("the core returns a pairing link");
    let request = pairing::PairRequest {
        code: link.code.clone().expect("the link carries a code"),
        device_name: "Arco Mobile (desktop build)".into(),
        proposed_session: random::proposed_session(),
    };
    let session = net::pair(&Endpoint::new(link.origin.clone()), &request).expect("pairing");
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let secrets = arco_mobile::secrets::platform_store(&dir);
    let mut book = HostBook::open(&dir).unwrap();
    let record = HostRecord {
        id: random::hex(8),
        origin: link.origin.clone(),
        relay: None,
        label: link.origin.host().to_owned(),
        device_name: request.device_name,
        device_id: pairing::device_id(&session.session).unwrap().to_owned(),
        paired_at: now_ms(),
        last_connected_at: None,
    };
    book.add(record, &session.session, secrets.as_ref())
        .unwrap();
    println!("paired with {}", link.origin);
}

/// Signs in locally, enables local network access and returns a pairing link.
async fn pairing_link(port: u16, token: &str) -> String {
    let authority = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(authority.as_str()).await.unwrap();
    let body = serde_json::to_vec(&json!({ "token": token })).unwrap();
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
    let local: Value = serde_json::from_slice(&response.body).unwrap();
    let stream = TcpStream::connect(authority.as_str()).await.unwrap();
    let (mut socket, _) = client_async(format!("ws://{authority}/api/ws"), stream)
        .await
        .unwrap();
    let calls = [
        json!({"id": 1, "method": "app.hello", "params": {"clientName": "dev-seed", "protocolVersion": 1, "session": local["session"]}}),
        json!({"id": 2, "method": "remote.set", "params": {"enabled": true, "lan": true}}),
        // The fixture's fake agent asks for a sign-in before it starts sessions.
        json!({"id": 3, "method": "agents.authenticate", "params": {"agentId": "fake", "methodId": "fake-login"}}),
        json!({"id": 4, "method": "remote.createPairing", "params": {}}),
    ];
    let mut link = None;
    for call in calls {
        let id = call["id"].as_u64();
        socket
            .send(Message::Text(call.to_string().into()))
            .await
            .unwrap();
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let frame: Value = serde_json::from_str(text.as_str()).unwrap();
            if frame["id"].as_u64() == id {
                if let Some(error) = frame.get("error") {
                    eprintln!("{}: {error}", call["method"]);
                }
                if let Some(url) = frame["result"]["url"].as_str() {
                    link = Some(url.to_owned());
                }
                break;
            }
        }
    }
    link.expect("a pairing link")
}
