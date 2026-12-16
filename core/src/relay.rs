//! Computers reached through an Arco relay.
//!
//! The desktop shows a temporary invitation `ARCO1.…` as a QR code, or a browser link carrying it
//! in the fragment. The phone checks the invitation and shows the relay address before it opens a
//! socket. Pairing then runs a Noise handshake through the relay with a fresh device key: both
//! screens show the same five code groups and the user approves on the computer. Every later
//! connection authenticates with that key, pinned to the computer's public key, so the relay only
//! forwards encrypted records. See `docs/design/relay/native_clients.md`.
//!
//! The device key and the route live in the secret store. The host record keeps the computer's
//! public key, which is not secret. The invitation's one-time key is never stored.

use std::{fmt, io};

use arco_relay_client::{Invitation, Target, Untrusted};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{tr, trf};

/// Longest invitation the desktop issues.
const MAX_INVITATION_BYTES: usize = 2048;

/// Finds the `ARCO1.` package in scanned or pasted text: the raw package, or the fragment of a
/// browser invitation such as `https://web.example/relay.html#ARCO1.…`. The link is never opened.
pub fn invitation_text(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.len() > MAX_INVITATION_BYTES * 2 {
        return None;
    }
    if text.starts_with("ARCO1.") {
        return Some(text);
    }
    let (_, fragment) = text.split_once('#')?;
    fragment.starts_with("ARCO1.").then_some(fragment)
}

/// Why an invitation cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidInvitation;

impl fmt::Display for InvalidInvitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(tr!(
            "邀请无效或已过期，请在电脑上重新生成邀请。",
            "The invitation is invalid or expired. Create a new one on the computer."
        ))
    }
}

impl std::error::Error for InvalidInvitation {}

/// Parses an invitation and checks its format, relay origin and expiry.
pub fn parse_invitation(text: &str) -> Result<Invitation, InvalidInvitation> {
    let package = invitation_text(text).ok_or(InvalidInvitation)?;
    Invitation::parse(package).map_err(|_| InvalidInvitation)
}

/// `host[:port]` of a relay origin, the part the user checks before connecting.
pub fn relay_address(origin: &str) -> &str {
    origin.strip_prefix("https://").unwrap_or(origin)
}

/// What the secret store keeps for one relay computer: this phone's private key and the route
/// that reaches the computer on its relay.
pub struct RelaySecret {
    pub key: Zeroizing<[u8; 32]>,
    pub route: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSecret {
    v: u8,
    key: String,
    route: String,
}

impl RelaySecret {
    /// A fresh device key for pairing with the computer behind `route`.
    pub fn generate(route: &str) -> io::Result<Self> {
        let key = arco_relay_client::generate_key().map_err(io::Error::other)?;
        Ok(Self {
            key: Zeroizing::new(key),
            route: route.to_owned(),
        })
    }

    pub fn encode(&self) -> Zeroizing<String> {
        let mut stored = StoredSecret {
            v: 1,
            key: URL_SAFE_NO_PAD.encode(*self.key),
            route: self.route.clone(),
        };
        let text = serde_json::to_string(&stored).expect("relay secrets serialize");
        stored.key.zeroize();
        Zeroizing::new(text)
    }

    pub fn decode(text: &str) -> Option<Self> {
        let mut stored: StoredSecret = serde_json::from_str(text).ok()?;
        let mut bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(&stored.key).ok()?);
        stored.key.zeroize();
        if stored.v != 1 || bytes.len() != 32 {
            return None;
        }
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&bytes);
        bytes.zeroize();
        Some(Self {
            key,
            route: stored.route,
        })
    }

    /// The relay target of the computer with this public key on `origin`.
    pub fn target(&self, origin: &str, host_key: &str) -> Result<Target, String> {
        let target = Target {
            origin: origin.to_owned(),
            route: self.route.clone(),
            host_key: host_key.to_owned(),
        };
        target.validate().map_err(|_| {
            tr!(
                "这台电脑的配对记录已损坏，请移除后重新配对。",
                "The pairing record of this computer is damaged. Remove it and pair again."
            )
            .to_owned()
        })?;
        Ok(target)
    }
}

/// Why relay pairing did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayPairFailure {
    /// The relay or the computer could not be reached before the encrypted channel existed.
    /// Nothing reached the computer, so it cannot have approved this phone.
    Unreachable(String),
    /// The channel existed, but the answer was lost or refused. The computer may still have
    /// approved this phone; connecting later finds out.
    Unfinished(String),
    /// Nobody approved on the computer within its time limit.
    NoAnswer,
    /// The peer did not prove the key named in the invitation.
    Untrusted,
}

impl fmt::Display for RelayPairFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) => f.write_str(&trf!(
                "{reason}。请检查网络和中继地址，再用新邀请重试。",
                "Pairing failed: {reason}. Check the network and the relay address, then try a new invitation."
            )),
            Self::Unfinished(reason) => f.write_str(&trf!(
                "配对没有完成：{reason}。电脑若已允许，点这台电脑即可连接；否则请移除后重新配对。",
                "Pairing did not finish: {reason}. If the computer allowed it, tap the computer to connect; otherwise remove it and pair again."
            )),
            Self::NoAnswer => f.write_str(tr!(
                "电脑没有在限定时间内允许。请移除后用新邀请重新配对。",
                "The computer did not allow this phone in time. Remove it and pair again with a new invitation."
            )),
            Self::Untrusted => f.write_str(tr!(
                "无法验证这台电脑的身份。请在电脑上重新生成邀请。",
                "Could not verify the computer. Create a new invitation on it."
            )),
        }
    }
}

/// Pairs over the relay with `key`. Blocks; call it off the UI thread. `on_code` receives the
/// code groups to compare as soon as the encrypted channel exists, before the computer answers.
/// Returns the device ID the computer assigned.
pub fn pair(
    invitation: Invitation,
    key: &[u8; 32],
    on_code: impl FnOnce(String),
) -> Result<String, RelayPairFailure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| RelayPairFailure::Unfinished(error.to_string()))?;
    runtime.block_on(async {
        let pending = arco_relay_client::pair(invitation, key)
            .await
            .map_err(|error| match failure(&error) {
                RelayPairFailure::Unfinished(reason) => RelayPairFailure::Unreachable(reason),
                other => other,
            })?;
        on_code(pending.fingerprint().to_owned());
        pending.finish().await.map_err(|error| {
            if error.is::<tokio::time::error::Elapsed>() {
                RelayPairFailure::NoAnswer
            } else {
                failure(&error)
            }
        })
    })
}

fn failure(error: &anyhow::Error) -> RelayPairFailure {
    if error.is::<Untrusted>() {
        RelayPairFailure::Untrusted
    } else {
        RelayPairFailure::Unfinished(describe(error))
    }
}

/// A short reason for a relay error, without network traces.
pub fn describe(error: &anyhow::Error) -> String {
    if error.is::<tokio::time::error::Elapsed>() {
        return tr!("中继或电脑没有及时响应", "the relay or the computer did not answer in time")
            .to_owned();
    }
    let text = error.to_string();
    if text.contains("relay connection failed") {
        tr!("无法连接中继服务器", "could not reach the relay").to_owned()
    } else if text.contains("relay closed") {
        tr!("中继连接已断开", "the relay closed the connection").to_owned()
    } else if text.contains("match failed") || text.contains("purpose mismatch") {
        tr!("电脑当前不在线", "the computer is not online").to_owned()
    } else if text.contains("protocol mismatch") {
        tr!(
            "中继服务器版本与本应用不兼容",
            "the relay speaks another protocol version"
        )
        .to_owned()
    } else {
        tr!("连接中断", "the connection was interrupted").to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invitation(expires_at: u64) -> String {
        let (_, host_key) = arco_relay_channel::generate_keypair().unwrap();
        let target = Target {
            origin: "https://relay.example.org:50000".into(),
            route: URL_SAFE_NO_PAD.encode([7u8; 24]),
            host_key,
        };
        Invitation::create(target, expires_at)
            .unwrap()
            .package()
            .unwrap()
    }

    fn later() -> u64 {
        crate::now_ms() as u64 + 600_000
    }

    #[test]
    fn invitations_come_raw_or_in_a_browser_link_fragment() {
        let package = invitation(later());
        assert_eq!(invitation_text(&format!("  {package}\n")), Some(package.as_str()));
        let link = format!("https://web.example.org/relay.html#{package}");
        assert_eq!(invitation_text(&link), Some(package.as_str()));
        assert_eq!(invitation_text("https://host.example.org/#pair=1234abcd"), None);
        assert_eq!(invitation_text("ARCO2.abc"), None);

        let parsed = parse_invitation(&link).unwrap();
        assert_eq!(relay_address(&parsed.origin), "relay.example.org:50000");
        assert_eq!(parsed.target().route, URL_SAFE_NO_PAD.encode([7u8; 24]));
    }

    #[test]
    fn expired_or_damaged_invitations_are_refused() {
        assert_eq!(
            parse_invitation(&invitation(1)).err(),
            Some(InvalidInvitation)
        );
        let mut damaged = invitation(later());
        damaged.truncate(damaged.len() - 4);
        assert!(parse_invitation(&damaged).is_err());
        assert!(parse_invitation("ARCO1.").is_err());
    }

    #[test]
    fn secrets_round_trip_and_reject_other_shapes() {
        let secret = RelaySecret::generate(&URL_SAFE_NO_PAD.encode([3u8; 24])).unwrap();
        let text = secret.encode();
        let back = RelaySecret::decode(&text).unwrap();
        assert_eq!(*back.key, *secret.key);
        assert_eq!(back.route, secret.route);
        assert!(RelaySecret::decode(r#"{"v":1,"key":"AAAA","route":"x"}"#).is_none());
        assert!(RelaySecret::decode(&text.replace("\"v\":1", "\"v\":2")).is_none());
        assert!(RelaySecret::decode("a.b").is_none());

        let (_, host_key) = arco_relay_channel::generate_keypair().unwrap();
        assert!(secret.target("https://relay.example.org", &host_key).is_ok());
        assert!(secret.target("https://relay.example.org/path", &host_key).is_err());
        assert!(secret.target("https://relay.example.org", "short").is_err());
    }

    #[test]
    fn pairing_reports_an_unreachable_relay_without_details() {
        // A port nothing listens on: the dial fails before any handshake.
        let target = Target {
            origin: "https://127.0.0.1:9".into(),
            route: URL_SAFE_NO_PAD.encode([1u8; 24]),
            host_key: arco_relay_channel::generate_keypair().unwrap().1,
        };
        let package = Invitation::create(target, later()).unwrap().package().unwrap();
        let invitation = parse_invitation(&package).unwrap();
        let key = arco_relay_client::generate_key().unwrap();
        let mut code = None;
        let result = pair(invitation, &key, |shown| code = Some(shown));
        assert!(code.is_none(), "no code before the channel exists");
        let Err(RelayPairFailure::Unreachable(reason)) = result else {
            panic!("expected an unreachable relay, got {result:?}");
        };
        assert!(!reason.contains("127.0.0.1"), "{reason}");
    }
}
