//! Random identifiers from the operating system's CSPRNG.

/// Lowercase hexadecimal of `bytes` random bytes.
///
/// # Panics
///
/// Panics when the operating system has no random source, which Arco cannot work without.
pub fn hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).expect("the operating system random source is unavailable");
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A fresh `clientMessageId` for `threads.start` or `threads.send`.
pub fn client_message_id() -> String {
    hex(16)
}

/// A device session proposal for `POST /api/auth/pair`: a 16-byte ID and a 32-byte secret, both
/// lowercase hexadecimal and separated by a dot, as `docs/API.md` requires.
pub fn proposed_session() -> String {
    format!("{}.{}", hex(16), hex(32))
}

#[cfg(test)]
mod tests {
    #[test]
    fn proposals_have_the_documented_shape() {
        let proposal = super::proposed_session();
        let (id, secret) = proposal.split_once('.').unwrap();
        assert_eq!((id.len(), secret.len()), (32, 64));
        assert!(
            proposal
                .bytes()
                .all(|byte| byte == b'.' || byte.is_ascii_hexdigit())
        );
        assert!(!proposal.bytes().any(|byte| byte.is_ascii_uppercase()));
        assert_ne!(proposal, super::proposed_session());
    }
}
