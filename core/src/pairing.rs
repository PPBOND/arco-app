//! Host origins, pairing links and the `POST /api/auth/pair` exchange.
//!
//! The desktop shows a pairing link `https://<host>/#pair=<code>` as text and as a QR code. The
//! phone sends the code only to the origin that link names, and only after the user confirmed
//! that origin. Plain HTTP is accepted only for a private or loopback IPv4 address, the one case
//! the host serves without TLS (local network access), and the screen must ask before using it.

use std::{fmt, net::Ipv4Addr, str::FromStr};

use arco_proto::rpc::AuthSession;
use serde::{Deserialize, Serialize};

use crate::{tr, trf};

/// Longest device name the host accepts.
pub const DEVICE_NAME_MAX_CHARS: usize = 100;

/// Where an Arco host serves paired devices: scheme, host and port, nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HostOrigin {
    secure: bool,
    host: String,
    port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingError {
    /// The text is not an `http(s)://host[:port]` address.
    InvalidAddress(&'static str),
    /// Plain HTTP to anything other than a private or loopback IPv4 address.
    InsecureAddress,
    /// The pairing code is missing or has characters the host never issues.
    InvalidCode,
    InvalidDeviceName,
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(reason) => f.write_str(&trf!(
                "不是有效的电脑地址：{reason}",
                "Not a valid host address: {reason}"
            )),
            Self::InsecureAddress => f.write_str(tr!(
                "只有 192.168.x.x 这类局域网地址可以使用不加密的 HTTP",
                "Plain HTTP is only allowed for a private network address such as 192.168.x.x"
            )),
            Self::InvalidCode => f.write_str(tr!(
                "请输入电脑上显示的配对码",
                "Enter the pairing code shown on the host"
            )),
            Self::InvalidDeviceName => f.write_str(&trf!(
                "请输入不超过 {DEVICE_NAME_MAX_CHARS} 个字符的设备名称",
                "Enter a device name of up to {DEVICE_NAME_MAX_CHARS} characters"
            )),
        }
    }
}

impl std::error::Error for PairingError {}

impl HostOrigin {
    /// Parses `https://host[:port]` (a trailing `/` is allowed). Text without a scheme is read
    /// as HTTPS.
    pub fn parse(input: &str) -> Result<Self, PairingError> {
        let input = input.trim();
        let (secure, rest) = split_scheme(input)?;
        let authority = match rest.find(['/', '?', '#']) {
            Some(end) => {
                if &rest[end..] != "/" {
                    return Err(PairingError::InvalidAddress(
                        tr!("请去掉路径、查询或片段", "remove the path, query or fragment"),
                    ));
                }
                &rest[..end]
            }
            None => rest,
        };
        Self::from_authority(secure, authority)
    }

    fn from_authority(secure: bool, authority: &str) -> Result<Self, PairingError> {
        if authority.is_empty() {
            return Err(PairingError::InvalidAddress(tr!("缺少主机名", "the host is missing")));
        }
        if authority.contains(['@', '\\', ' ']) {
            return Err(PairingError::InvalidAddress(
                tr!("不能包含账号信息或空格", "credentials and spaces are not allowed"),
            ));
        }
        let (host, port) = split_port(authority)?;
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let ipv4 = Ipv4Addr::from_str(&host).ok();
        if host.starts_with('[') {
            let inner = &host[1..host.len() - 1];
            if inner.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(PairingError::InvalidAddress(
                    tr!("IPv6 地址无效", "the IPv6 address is not valid"),
                ));
            }
        } else if ipv4.is_none() && !is_dns_name(&host) {
            return Err(PairingError::InvalidAddress(
                tr!("主机名只能包含字母、数字、点和连字符", "use letters, digits, dots and hyphens in the host name"),
            ));
        }
        if !secure && !ipv4.is_some_and(|ip| ip.is_private() || ip.is_loopback()) {
            return Err(PairingError::InsecureAddress);
        }
        let port = port.unwrap_or(if secure { 443 } else { 80 });
        Ok(Self { secure, host, port })
    }

    /// `true` for the plain-HTTP local network listener, which the user must confirm.
    pub fn is_insecure(&self) -> bool {
        !self.secure
    }

    pub fn is_secure(&self) -> bool {
        self.secure
    }

    /// The host name or address literal, as used for TLS server name checks.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// `host[:port]` with the default port left out, the value of the `Host` header.
    pub fn authority(&self) -> String {
        let default = if self.secure { 443 } else { 80 };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// The WebSocket URL of the RPC endpoint.
    pub fn ws_url(&self) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        format!("{scheme}://{}/api/ws", self.authority())
    }
}

impl fmt::Display for HostOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.secure { "https" } else { "http" };
        write!(f, "{scheme}://{}", self.authority())
    }
}

impl TryFrom<String> for HostOrigin {
    type Error = PairingError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<HostOrigin> for String {
    fn from(origin: HostOrigin) -> Self {
        origin.to_string()
    }
}

fn split_scheme(input: &str) -> Result<(bool, &str), PairingError> {
    let Some((scheme, rest)) = input.split_once("://") else {
        return Ok((true, input));
    };
    match scheme.to_ascii_lowercase().as_str() {
        "https" => Ok((true, rest)),
        "http" => Ok((false, rest)),
        _ => Err(PairingError::InvalidAddress(tr!("请使用 https:// 地址", "use an https:// address"))),
    }
}

fn split_port(authority: &str) -> Result<(&str, Option<u16>), PairingError> {
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']').ok_or(PairingError::InvalidAddress(
            tr!("IPv6 地址缺少右方括号", "the IPv6 address is not closed"),
        ))?;
        let rest = &authority[end + 1..];
        let port = match rest.strip_prefix(':') {
            Some(port) => Some(port),
            None if rest.is_empty() => None,
            None => {
                return Err(PairingError::InvalidAddress(
                    tr!("主机名后有多余内容", "unexpected text after the host"),
                ));
            }
        };
        (&authority[..=end], port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = port
        .map(|port| {
            port.parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or(PairingError::InvalidAddress(
                    tr!("端口必须是 1 到 65535 之间的数字", "the port is not a number from 1 to 65535"),
                ))
        })
        .transpose()?;
    Ok((host, port))
}

fn is_dns_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// What a scanned or pasted pairing link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLink {
    pub origin: HostOrigin,
    /// The one-time code from `#pair=` (or the older `?code=`), when the link carries one.
    pub code: Option<String>,
}

/// Parses the text of a QR code, a pasted link or a typed address.
pub fn parse_link(text: &str) -> Result<PairingLink, PairingError> {
    let text = text.trim();
    let (secure, rest) = split_scheme(text)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = HostOrigin::from_authority(secure, &rest[..end])?;
    let tail = &rest[end..];
    let (before_fragment, fragment) = tail.split_once('#').unwrap_or((tail, ""));
    let (path, query) = before_fragment
        .split_once('?')
        .unwrap_or((before_fragment, ""));
    if !path.is_empty() && path != "/" {
        return Err(PairingError::InvalidAddress(
            tr!("配对链接在主机名后不应有路径", "a pairing link has no path after the host"),
        ));
    }
    let code = form_value(fragment, "pair").or_else(|| form_value(query, "code"));
    let code = code.map(|code| normalize_code(&code)).transpose()?;
    Ok(PairingLink { origin, code })
}

fn form_value(form: &str, key: &str) -> Option<String> {
    form.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        (name == key).then(|| value.to_owned())
    })
}

/// Normalizes a typed or scanned code. The host issues lowercase hexadecimal, so letters are
/// lowercased and the spacing the desktop shows between groups is removed.
pub fn normalize_code(input: &str) -> Result<String, PairingError> {
    let code: String = input
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if (4..=64).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        Ok(code)
    } else {
        Err(PairingError::InvalidCode)
    }
}

/// Checks and trims the name the host will list for this phone.
pub fn normalize_device_name(input: &str) -> Result<String, PairingError> {
    let name = input.trim();
    if name.is_empty() || name.chars().count() > DEVICE_NAME_MAX_CHARS {
        return Err(PairingError::InvalidDeviceName);
    }
    Ok(name.to_owned())
}

/// The body of `POST /api/auth/pair`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequest {
    pub code: String,
    pub device_name: String,
    /// Kept across retries of the same code and name, so a lost response can be repeated
    /// without consuming another code.
    pub proposed_session: String,
}

/// Why pairing failed, mapped from the host's HTTP status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairFailure {
    /// 401: the code is wrong, expired or already used, or remote access was turned off.
    Rejected,
    /// 429: too many attempts from this network or overall.
    RateLimited,
    /// 400: the host refused the device name or proposal.
    BadRequest,
    /// 403: the host does not serve this address for paired devices.
    Forbidden,
    /// The response was lost or unreadable. Retrying with the same proposal is safe.
    Network(String),
    Unexpected(u16),
}

impl fmt::Display for PairFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected => f.write_str(tr!(
                "电脑拒绝了这个配对码，它可能有误、已过期或已被使用。",
                "The host rejected the code. It may be wrong, expired or already used."
            )),
            Self::RateLimited => f.write_str(tr!(
                "配对尝试次数过多。请在电脑上生成新的配对码，稍后再试。",
                "Too many pairing attempts. Create a new code on the host and try again later."
            )),
            Self::BadRequest => f.write_str(tr!(
                "电脑拒绝了这个设备名称或会话请求。",
                "The host refused this device name or session proposal."
            )),
            Self::Forbidden => f.write_str(tr!(
                "电脑没有在这个地址开放已配对设备的访问。请确认远程访问已开启且地址一致。",
                "The host does not accept paired devices at this address. Check that remote access is on and the address matches."
            )),
            Self::Network(error) => f.write_str(&trf!(
                "无法连接到电脑：{error}",
                "Could not reach the host: {error}"
            )),
            Self::Unexpected(status) => f.write_str(&trf!(
                "电脑返回了 HTTP {status}。",
                "The host answered with HTTP {status}."
            )),
        }
    }
}

/// Interprets the response to `POST /api/auth/pair`.
pub fn pair_outcome(status: u16, body: &[u8]) -> Result<AuthSession, PairFailure> {
    match status {
        200 => {
            let session: AuthSession = serde_json::from_slice(body).map_err(|error| {
                PairFailure::Network(trf!(
                    "回复无法识别：{error}",
                    "unreadable response: {error}"
                ))
            })?;
            if !session.remote_client || device_id(&session.session).is_none() {
                return Err(PairFailure::Network(
                    tr!(
                        "电脑返回了意外的会话",
                        "the host returned an unexpected session"
                    )
                    .into(),
                ));
            }
            Ok(session)
        }
        400 => Err(PairFailure::BadRequest),
        401 => Err(PairFailure::Rejected),
        403 => Err(PairFailure::Forbidden),
        429 => Err(PairFailure::RateLimited),
        status => Err(PairFailure::Unexpected(status)),
    }
}

/// The device ID part of a paired session `<id>.<secret>`, which `remote.revokeDevice` takes.
pub fn device_id(session: &str) -> Option<&str> {
    let (id, secret) = session.split_once('.')?;
    let hex = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_hexdigit());
    (hex(id) && hex(secret)).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_from_the_desktop_name_the_origin_and_code() {
        let link = parse_link("https://Arco.Example.TEST/#pair=1a2b3c4d").unwrap();
        assert_eq!(link.origin.to_string(), "https://arco.example.test");
        assert_eq!(link.origin.authority(), "arco.example.test");
        assert_eq!(link.origin.ws_url(), "wss://arco.example.test/api/ws");
        assert_eq!(link.code.as_deref(), Some("1a2b3c4d"));

        let tailnet = parse_link("https://host.tailnet.ts.net:8443/#pair=ABCD-1234").unwrap();
        assert_eq!(tailnet.origin.port(), 8443);
        assert_eq!(tailnet.origin.authority(), "host.tailnet.ts.net:8443");
        assert_eq!(tailnet.code.as_deref(), Some("abcd1234"));

        let legacy = parse_link("https://arco.example.test/?code=beef0001").unwrap();
        assert_eq!(legacy.code.as_deref(), Some("beef0001"));

        let lan = parse_link("http://192.168.1.20:47600/#pair=00ff00ff").unwrap();
        assert!(lan.origin.is_insecure());
        assert_eq!(lan.origin.ws_url(), "ws://192.168.1.20:47600/api/ws");

        let typed = parse_link("arco.example.test").unwrap();
        assert!(typed.origin.is_secure());
        assert_eq!(typed.code, None);
    }

    #[test]
    fn plain_http_is_limited_to_private_ipv4() {
        for address in [
            "http://arco.example.test/#pair=1234abcd",
            "http://8.8.8.8:47600/",
            "http://localhost:47600/",
            "http://[fd00::1]:47600/",
        ] {
            assert_eq!(
                parse_link(address),
                Err(PairingError::InsecureAddress),
                "{address}"
            );
        }
        for address in [
            "http://10.0.0.2:1/",
            "http://172.16.5.4/",
            "http://127.0.0.1:47600",
        ] {
            assert!(
                parse_link(address).unwrap().origin.is_insecure(),
                "{address}"
            );
        }
    }

    #[test]
    fn origins_reject_credentials_paths_and_other_schemes() {
        for address in [
            "https://user:pass@arco.example.test/",
            "https://arco.example.test/app",
            "https://arco.example.test:0/",
            "https://arco.example.test:70000/",
            "wss://arco.example.test/",
            "https://exa mple.test/",
            "https://-bad.example.test/",
            "https://",
        ] {
            assert!(HostOrigin::parse(address).is_err(), "{address}");
        }
        assert!(parse_link("https://arco.example.test/path#pair=1234").is_err());
        let ipv6 = HostOrigin::parse("https://[fd00::1]:8443/").unwrap();
        assert_eq!(ipv6.authority(), "[fd00::1]:8443");
    }

    #[test]
    fn origins_round_trip_through_their_stored_text() {
        let origin = HostOrigin::parse("HTTPS://Arco.Example.Test:443/").unwrap();
        let stored = serde_json::to_string(&origin).unwrap();
        assert_eq!(stored, "\"https://arco.example.test\"");
        assert_eq!(serde_json::from_str::<HostOrigin>(&stored).unwrap(), origin);
        assert!(serde_json::from_str::<HostOrigin>("\"http://8.8.8.8\"").is_err());
    }

    #[test]
    fn codes_and_device_names_are_normalized() {
        assert_eq!(normalize_code(" 1A2B 3C4D ").unwrap(), "1a2b3c4d");
        assert_eq!(normalize_code("12"), Err(PairingError::InvalidCode));
        assert_eq!(normalize_code("12;drop"), Err(PairingError::InvalidCode));
        assert_eq!(normalize_device_name("  Pixel 9  ").unwrap(), "Pixel 9");
        assert!(normalize_device_name("   ").is_err());
        assert!(normalize_device_name(&"x".repeat(101)).is_err());
        assert!(normalize_device_name(&"界".repeat(100)).is_ok());
    }

    #[test]
    fn pair_responses_map_to_outcomes() {
        let session = format!("{}.{}", "a".repeat(32), "b".repeat(64));
        let body = format!(r#"{{"session":"{session}","remoteClient":true}}"#);
        let paired = pair_outcome(200, body.as_bytes()).unwrap();
        assert_eq!(device_id(&paired.session), Some("a".repeat(32).as_str()));
        let local = format!(r#"{{"session":"{session}","remoteClient":false}}"#);
        assert!(matches!(
            pair_outcome(200, local.as_bytes()),
            Err(PairFailure::Network(_))
        ));
        assert_eq!(pair_outcome(401, b"").err(), Some(PairFailure::Rejected));
        assert_eq!(pair_outcome(429, b"").err(), Some(PairFailure::RateLimited));
        assert_eq!(pair_outcome(400, b"").err(), Some(PairFailure::BadRequest));
        assert_eq!(pair_outcome(403, b"").err(), Some(PairFailure::Forbidden));
        assert_eq!(
            pair_outcome(502, b"").err(),
            Some(PairFailure::Unexpected(502))
        );
    }

    #[test]
    fn pair_requests_use_the_wire_field_names() {
        let request = PairRequest {
            code: "1234abcd".into(),
            device_name: "Phone".into(),
            proposed_session: "a.b".into(),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({"code": "1234abcd", "deviceName": "Phone", "proposedSession": "a.b"})
        );
    }
}
