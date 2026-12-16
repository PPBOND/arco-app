//! The two HTTP calls a paired device makes before its WebSocket: `POST /api/auth/pair` and
//! `GET /api/auth/session`. Each uses one connection with `Connection: close`, so a response ends
//! at its declared length, its last chunk or the end of the stream.

use std::io;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The host answers authentication calls with a few hundred bytes.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// One request on a connected (and, for HTTPS, already encrypted) stream.
pub async fn request<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    method: &str,
    authority: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<&[u8]>,
) -> io::Result<Response> {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nAccept: application/json\r\nUser-Agent: ArcoMobile/{}\r\n",
        env!("CARGO_PKG_VERSION")
    );
    if let Some(token) = bearer {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if let Some(body) = body {
        stream.write_all(body).await?;
    }
    stream.flush().await?;

    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(response) = parse(&buffer, false)? {
            return Ok(response);
        }
        let read = match stream.read(&mut chunk).await {
            Ok(read) => read,
            // Many TLS servers and proxies close without close_notify after `Connection: close`.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => 0,
            Err(error) => return Err(error),
        };
        if read == 0 {
            return parse(&buffer, true)?.ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "incomplete HTTP response")
            });
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_RESPONSE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP response too large",
            ));
        }
    }
}

/// Returns the response once `bytes` hold all of it. `ended` means no more bytes will come.
pub fn parse(bytes: &[u8], ended: bool) -> io::Result<Option<Response>> {
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut response = httparse::Response::new(&mut headers);
    let head_len = match response.parse(bytes) {
        Ok(httparse::Status::Complete(len)) => len,
        Ok(httparse::Status::Partial) if ended => {
            return Err(invalid("truncated HTTP response head"));
        }
        Ok(httparse::Status::Partial) => return Ok(None),
        Err(error) => return Err(invalid(&format!("malformed HTTP response: {error}"))),
    };
    let status = response
        .code
        .ok_or_else(|| invalid("missing HTTP status"))?;
    let header = |name: &str| {
        response
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .map(|header| {
                String::from_utf8_lossy(header.value)
                    .trim()
                    .to_ascii_lowercase()
            })
    };
    let rest = &bytes[head_len..];
    if header("transfer-encoding").is_some_and(|value| value.ends_with("chunked")) {
        return match dechunk(rest)? {
            Some(body) => Ok(Some(Response { status, body })),
            None if ended => Err(invalid("truncated chunked HTTP body")),
            None => Ok(None),
        };
    }
    if let Some(length) = header("content-length") {
        let length: usize = length
            .parse()
            .map_err(|_| invalid("invalid Content-Length"))?;
        return match rest.get(..length) {
            Some(body) => Ok(Some(Response {
                status,
                body: body.to_vec(),
            })),
            None if ended => Err(invalid("truncated HTTP body")),
            None => Ok(None),
        };
    }
    // No length: the body runs until the server closes the connection.
    Ok(ended.then(|| Response {
        status,
        body: rest.to_vec(),
    }))
}

fn dechunk(mut bytes: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    loop {
        let Some(line_end) = bytes.windows(2).position(|window| window == b"\r\n") else {
            return Ok(None);
        };
        let size_text =
            std::str::from_utf8(&bytes[..line_end]).map_err(|_| invalid("invalid chunk size"))?;
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        let size =
            usize::from_str_radix(size_text, 16).map_err(|_| invalid("invalid chunk size"))?;
        bytes = &bytes[line_end + 2..];
        if size == 0 {
            return Ok(Some(body));
        }
        if bytes.len() < size + 2 {
            return Ok(None);
        }
        body.extend_from_slice(&bytes[..size]);
        if &bytes[size..size + 2] != b"\r\n" {
            return Err(invalid("chunk not terminated"));
        }
        bytes = &bytes[size + 2..];
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_length_bodies_complete_before_the_stream_ends() {
        let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\ncache-control: no-store\r\n\r\n{\"ok\":true}";
        assert_eq!(parse(&wire[..wire.len() - 1], false).unwrap(), None);
        let response = parse(wire, false).unwrap().unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"{\"ok\":true}");
        assert!(parse(&wire[..wire.len() - 1], true).is_err());
    }

    #[test]
    fn chunked_bodies_are_reassembled() {
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n4;ext=1\r\n:12}\r\n0\r\n\r\n";
        let response = parse(wire, false).unwrap().unwrap();
        assert_eq!(response.body, b"{\"a\":12}");
        assert_eq!(parse(&wire[..wire.len() - 7], false).unwrap(), None);
    }

    #[test]
    fn bodies_without_length_end_with_the_connection() {
        let wire = b"HTTP/1.1 401 Unauthorized\r\n\r\n";
        assert_eq!(parse(wire, false).unwrap(), None);
        assert_eq!(parse(wire, true).unwrap().unwrap().status, 401);
        assert!(parse(b"HTTP/1.1 2", true).is_err());
        assert!(parse(b"garbage\r\n\r\n", false).is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn requests_carry_the_host_bearer_and_json_body() {
        let (mut client, mut server) = tokio::io::duplex(4096);
        let serve = tokio::spawn(async move {
            let mut received = Vec::new();
            let mut buffer = [0u8; 1024];
            while !received.ends_with(b"{}") {
                let read = server.read(&mut buffer).await.unwrap();
                received.extend_from_slice(&buffer[..read]);
            }
            server
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]")
                .await
                .unwrap();
            String::from_utf8(received).unwrap()
        });
        let response = request(
            &mut client,
            "POST",
            "arco.example.test:8443",
            "/api/auth/pair",
            Some("secret"),
            Some(b"{}"),
        )
        .await
        .unwrap();
        assert_eq!(
            (response.status, response.body.as_slice()),
            (200, &b"[]"[..])
        );
        let sent = serve.await.unwrap();
        assert!(
            sent.starts_with("POST /api/auth/pair HTTP/1.1\r\nHost: arco.example.test:8443\r\n")
        );
        assert!(sent.contains("Authorization: Bearer secret\r\n"));
        assert!(sent.contains("Content-Length: 2\r\n\r\n{}"));
        assert!(!sent.to_ascii_lowercase().contains("origin:"));
    }
}
