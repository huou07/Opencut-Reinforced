//! Content digests, spelled once.
//!
//! Three parts of the tree record a SHA-256 of bytes: the cache, the source
//! fingerprint and (now) the asset catalogue. Each of them needs the same two
//! things — the digest, and the lowercase hex a project file can store — so the
//! spelling lives here rather than being copied into a fourth file. A digest that
//! two writers spelled differently is a digest that can never match.
use sha2::{Digest, Sha256};

/// The SHA-256 of [bytes] as sixty-four lowercase hex characters.
///
/// Lowercase hex because that is what `AssetSource::sha256` documents and what a
/// comparison with a recorded digest expects: an uppercase spelling is the same
/// bytes and would compare unequal.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest: [u8; 32] = hasher.finalize().into();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_is_lowercase_hex_of_the_right_length() {
        let text = sha256_hex(b"");
        assert_eq!(text.len(), 64);
        assert!(
            text.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "a digest must be lowercase hex, got {text}"
        );
        // The empty string's digest, from the standard: a fixed vector, so this
        // lane fails if the hashing is ever swapped for something else.
        assert_eq!(
            text,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn one_changed_byte_changes_the_digest() {
        assert_ne!(sha256_hex(b"or"), sha256_hex(b"or "));
    }
}
