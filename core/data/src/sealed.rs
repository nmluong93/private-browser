//! Encrypted files outside the database: the saved session and settings
//! (ADR 0010). They hold open tabs' URLs and titles and the sites with
//! shields off, so they get the same protection as history.
//!
//! A sealed file is `MAGIC || kind || nonce || XChaCha20-Poly1305(data)`,
//! under a key derived from the store's master key for this purpose only.
//! The magic and kind are authenticated, so a session cannot be passed off
//! as settings. Opening the sealer does not open the database, so settings
//! can be read at launch without that cost.

use std::fmt;
use std::sync::Arc;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use pb_ports::{PlatformPort, SecureStore};

use crate::Error;
use crate::crypto::{derive_key, load_or_create_master};

const MAGIC: &[u8; 6] = b"PBSEAL";
const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = MAGIC.len() + 2;
/// Largest plaintext a sealed file may hold.
pub const MAX_SEALED_BYTES: usize = 8 * 1024 * 1024;

/// What a sealed file holds. Part of the authenticated header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedKind {
    /// The saved session (open tabs).
    Session,
    /// The settings file.
    Settings,
}

impl SealedKind {
    fn byte(self) -> u8 {
        match self {
            Self::Session => 1,
            Self::Settings => 2,
        }
    }
}

/// Seals and opens the session and settings files.
pub struct FileSealer {
    cipher: XChaCha20Poly1305,
    platform: Arc<dyn PlatformPort>,
}

// The cipher holds key material; print nothing about it.
impl fmt::Debug for FileSealer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileSealer(..)")
    }
}

impl FileSealer {
    /// A sealer using the store's master key from `secrets` (created on
    /// first use, as [`DataStore::open`](crate::DataStore::open) does).
    /// After [`DataStore::erase`](crate::DataStore::erase) removes the key,
    /// files sealed before can never be opened again. A sealer opened
    /// before the erase still holds the old key: drop it and open a new one
    /// (which creates a new key), then seal the settings again, or the next
    /// launch cannot read them.
    pub fn open(secrets: &dyn SecureStore, platform: Arc<dyn PlatformPort>) -> Result<Self, Error> {
        let master = load_or_create_master(secrets, platform.as_ref())?;
        let key = derive_key(&master, b"pb-data/files/v1")?;
        Ok(Self {
            cipher: XChaCha20Poly1305::new((&*key).into()),
            platform,
        })
    }

    /// Encrypt `plain` as a file of `kind`.
    pub fn seal(&self, kind: SealedKind, plain: &[u8]) -> Result<Vec<u8>, Error> {
        if plain.len() > MAX_SEALED_BYTES {
            return Err(Error::TooLong);
        }
        let header = header(kind);
        let mut nonce = [0u8; NONCE_LEN];
        self.platform.fill_random(&mut nonce)?;
        let sealed = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: &header,
                },
            )
            .map_err(|_| Error::Corrupt)?;
        let mut out = Vec::with_capacity(HEADER_LEN + NONCE_LEN + sealed.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Decrypt a file of `kind`. Fails with [`Error::Corrupt`] if it was
    /// changed, is of another kind, or was sealed under another key.
    pub fn unseal(&self, kind: SealedKind, file: &[u8]) -> Result<Vec<u8>, Error> {
        // Tag (16 bytes) included; anything larger was never ours.
        if file.len() > HEADER_LEN + NONCE_LEN + MAX_SEALED_BYTES + 16 {
            return Err(Error::TooLong);
        }
        let header = header(kind);
        let rest = file.strip_prefix(header.as_slice()).ok_or(Error::Corrupt)?;
        if rest.len() < NONCE_LEN {
            return Err(Error::Corrupt);
        }
        let (nonce, sealed) = rest.split_at(NONCE_LEN);
        self.cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: &header,
                },
            )
            .map_err(|_| Error::Corrupt)
    }

    /// Whether `file` looks like a sealed file (any kind). Lets a shell
    /// tell an old plain file from a sealed one, to migrate it once.
    pub fn is_sealed(file: &[u8]) -> bool {
        file.starts_with(MAGIC)
    }
}

fn header(kind: SealedKind) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..MAGIC.len()].copy_from_slice(MAGIC);
    h[MAGIC.len()] = VERSION;
    h[MAGIC.len() + 1] = kind.byte();
    h
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

    use super::*;

    fn sealer(secrets: &InMemorySecureStore) -> FileSealer {
        FileSealer::open(secrets, Arc::new(FakePlatform::new(7))).unwrap()
    }

    #[test]
    fn sealed_files_round_trip_and_hide_their_content() {
        let secrets = InMemorySecureStore::default();
        let s = sealer(&secrets);
        let plain = br#"{"tabs":["https://private.example/secret"]}"#;
        let file = s.seal(SealedKind::Session, plain).unwrap();
        assert!(FileSealer::is_sealed(&file));
        assert!(!file.windows(6).any(|w| w == b"secret"));
        assert_eq!(s.unseal(SealedKind::Session, &file).unwrap(), plain);
    }

    #[test]
    fn a_file_reopens_with_the_key_from_the_secure_store() {
        let secrets = InMemorySecureStore::default();
        let file = sealer(&secrets).seal(SealedKind::Settings, b"x").unwrap();
        assert_eq!(
            sealer(&secrets)
                .unseal(SealedKind::Settings, &file)
                .unwrap(),
            b"x"
        );
    }

    #[test]
    fn regression_a_session_cannot_be_opened_as_settings() {
        let secrets = InMemorySecureStore::default();
        let s = sealer(&secrets);
        let file = s.seal(SealedKind::Session, b"x").unwrap();
        assert_eq!(s.unseal(SealedKind::Settings, &file), Err(Error::Corrupt));
        // Rewriting the kind byte breaks authentication too.
        let mut swapped = file.clone();
        swapped[MAGIC.len() + 1] = SealedKind::Settings.byte();
        assert_eq!(
            s.unseal(SealedKind::Settings, &swapped),
            Err(Error::Corrupt)
        );
    }

    #[test]
    fn changed_truncated_or_foreign_files_are_refused() {
        let secrets = InMemorySecureStore::default();
        let s = sealer(&secrets);
        let file = s.seal(SealedKind::Session, b"hello").unwrap();
        let mut flipped = file.clone();
        *flipped.last_mut().unwrap() ^= 1;
        assert_eq!(s.unseal(SealedKind::Session, &flipped), Err(Error::Corrupt));
        assert_eq!(
            s.unseal(SealedKind::Session, &file[..20]),
            Err(Error::Corrupt)
        );
        assert_eq!(
            s.unseal(SealedKind::Session, b"{\"plain\":1}"),
            Err(Error::Corrupt)
        );
        // Another device: another random master key.
        let other = FileSealer::open(
            &InMemorySecureStore::default(),
            Arc::new(FakePlatform::new(99)),
        )
        .unwrap();
        assert_eq!(
            other.unseal(SealedKind::Session, &file),
            Err(Error::Corrupt)
        );
    }

    #[test]
    fn sizes_are_bounded() {
        let secrets = InMemorySecureStore::default();
        let s = sealer(&secrets);
        let big = vec![0u8; MAX_SEALED_BYTES + 1];
        assert_eq!(s.seal(SealedKind::Session, &big), Err(Error::TooLong));
        assert_eq!(
            s.unseal(SealedKind::Session, &vec![0u8; MAX_SEALED_BYTES + 100]),
            Err(Error::TooLong)
        );
    }

    #[test]
    fn the_file_key_is_not_the_history_key() {
        // Same master key, different purpose labels.
        let secrets = InMemorySecureStore::default();
        let platform = FakePlatform::new(1);
        let master = load_or_create_master(&secrets, &platform).unwrap();
        let files = derive_key(&master, b"pb-data/files/v1").unwrap();
        let history = derive_key(&master, b"pb-data/encrypt/v1").unwrap();
        assert_ne!(*files, *history);
    }

    #[test]
    fn debug_output_shows_no_key() {
        let secrets = InMemorySecureStore::default();
        assert_eq!(format!("{:?}", sealer(&secrets)), "FileSealer(..)");
    }
}
