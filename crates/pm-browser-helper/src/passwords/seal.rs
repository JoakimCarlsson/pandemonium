//! Sealing text with a key the sealed bytes do not hold.
//!
//! The text is sealed with AES-256-GCM under a fresh random nonce, which is
//! written first; the tag closes the ciphertext, so changed bytes never open.

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};

/// A key of AES-256.
pub type Key = [u8; 32];

/// The length of the nonce of AES-256-GCM, in bytes.
const NONCE: usize = 12;

/// The length of the tag of AES-256-GCM, in bytes.
const TAG: usize = 16;

/// `N` random bytes from the system's source of randomness.
///
/// # Panics
///
/// Panics when the system has no source of randomness, which leaves nothing
/// safe to seal with.
#[must_use]
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).expect("the system has a source of randomness");
    bytes
}

/// Seals `text` with `key`: a fresh nonce, then the ciphertext and its tag.
///
/// # Panics
///
/// Panics when the system has no source of randomness.
#[must_use]
pub fn seal(key: &Key, text: &str) -> Vec<u8> {
    let nonce: [u8; NONCE] = random();
    let cipher = Aes256Gcm::new(&(*key).into());
    let body = cipher
        .encrypt(&Nonce::from(nonce), text.as_bytes())
        .expect("a message of this size can be sealed");
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&body);
    sealed
}

/// Opens what [`seal`] sealed with `key`.
///
/// # Errors
///
/// Fails when the bytes are too short to have been sealed, when `key` is not
/// the key they were sealed with, or when they were changed.
pub fn open(key: &Key, sealed: &[u8]) -> Result<String, &'static str> {
    if sealed.len() < NONCE + TAG {
        return Err("too short to have been sealed");
    }
    let (nonce, body) = sealed.split_at(NONCE);
    let nonce: [u8; NONCE] = nonce.try_into().map_err(|_| "the nonce is cut short")?;
    let plain = Aes256Gcm::new(&(*key).into())
        .decrypt(&Nonce::from(nonce), body)
        .map_err(|_| "the bytes do not open with this key")?;
    String::from_utf8(plain).map_err(|_| "the text is not text")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sealed text opens with its key and not with another, and a changed byte stops it opening.
    #[test]
    fn text_opens_only_with_its_key_and_unchanged() {
        let key: Key = random();
        let mut sealed = seal(&key, "hunter2");
        assert_eq!(open(&key, &sealed).as_deref(), Ok("hunter2"));
        assert!(open(&random(), &sealed).is_err());
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(open(&key, &sealed).is_err());
        assert!(open(&key, &[0; 4]).is_err());
    }

    /// Two seals of the same text differ, since each takes a fresh nonce.
    #[test]
    fn nonces_are_fresh() {
        let key: Key = random();
        assert_ne!(seal(&key, "same"), seal(&key, "same"));
    }
}
