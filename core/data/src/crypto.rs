//! Field encryption for stored browsing data (ADR 0006).
//!
//! One random 256-bit master key lives in the platform secure store. Two
//! keys are derived from it with HMAC-SHA256: one for XChaCha20-Poly1305
//! encryption of URLs and titles, one for a keyed hash ("blind index") of
//! each URL, so rows can be found by URL without storing it in clear.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use pb_ports::{PlatformPort, SecureStore};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

use std::sync::{Mutex, PoisonError};

/// Name of the master key in the secure store.
pub const KEY_NAME: &str = "pb.data.master-key.v1";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
/// Length of a URL's blind index.
pub(crate) const INDEX_LEN: usize = 16;

type HmacSha256 = Hmac<Sha256>;

/// Keys for one store. Zeroed when dropped.
pub(crate) struct Keys {
    cipher: XChaCha20Poly1305,
    index_key: Zeroizing<[u8; KEY_LEN]>,
}

impl Keys {
    /// Load the master key, creating it on first use.
    pub(crate) fn load_or_create(
        store: &dyn SecureStore,
        platform: &dyn PlatformPort,
    ) -> Result<Self, Error> {
        Self::derive(&*load_or_create_master(store, platform)?)
    }

    fn derive(master: &[u8; KEY_LEN]) -> Result<Self, Error> {
        let mut enc = derive(master, b"pb-data/encrypt/v1")?;
        let cipher = XChaCha20Poly1305::new((&enc).into());
        enc.zeroize();
        Ok(Self {
            cipher,
            index_key: Zeroizing::new(derive(master, b"pb-data/index/v1")?),
        })
    }

    /// Keyed hash of a URL, used to look rows up without the URL in clear.
    pub(crate) fn index(&self, url: &str) -> Result<[u8; INDEX_LEN], Error> {
        let mut mac = mac(self.index_key.as_ref())?;
        mac.update(url.as_bytes());
        let full = mac.finalize().into_bytes();
        let mut out = [0u8; INDEX_LEN];
        out.copy_from_slice(&full[..INDEX_LEN]);
        Ok(out)
    }

    /// Encrypt `plain`, bound to `context` (table and row), as
    /// `nonce || ciphertext`.
    pub(crate) fn seal(
        &self,
        platform: &dyn PlatformPort,
        plain: &[u8],
        context: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let mut nonce = [0u8; NONCE_LEN];
        platform.fill_random(&mut nonce)?;
        let sealed = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: context,
                },
            )
            .map_err(|_| Error::Corrupt)?;
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Decrypt what [`seal`](Self::seal) wrote with the same `context`.
    pub(crate) fn open(&self, blob: &[u8], context: &[u8]) -> Result<Vec<u8>, Error> {
        if blob.len() < NONCE_LEN {
            return Err(Error::Corrupt);
        }
        let (nonce, sealed) = blob.split_at(NONCE_LEN);
        self.cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: context,
                },
            )
            .map_err(|_| Error::Corrupt)
    }

    pub(crate) fn open_string(&self, blob: &[u8], context: &[u8]) -> Result<String, Error> {
        String::from_utf8(self.open(blob, context)?).map_err(|_| Error::Corrupt)
    }
}

/// The master key from the secure store, created on first use.
pub(crate) fn load_or_create_master(
    store: &dyn SecureStore,
    platform: &dyn PlatformPort,
) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
    // The store and the file sealer may open at the same time on first
    // launch. Without this lock both could find no key and both create
    // one; the one whose key was overwritten would write data that can
    // never be read again. A poisoned lock only means another thread
    // panicked; the get/put sequence is still safe to run.
    static CREATE: Mutex<()> = Mutex::new(());
    let _guard = CREATE.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(match store.get(KEY_NAME)? {
        Some(bytes) => {
            let bytes = Zeroizing::new(bytes);
            let master: [u8; KEY_LEN] =
                bytes.as_slice().try_into().map_err(|_| Error::InvalidKey)?;
            Zeroizing::new(master)
        }
        None => {
            let mut fresh = Zeroizing::new([0u8; KEY_LEN]);
            platform.fill_random(fresh.as_mut())?;
            store.put(KEY_NAME, fresh.as_ref())?;
            fresh
        }
    })
}

/// A key derived from the master key for one purpose (`label`).
pub(crate) fn derive_key(
    master: &[u8; KEY_LEN],
    label: &[u8],
) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
    Ok(Zeroizing::new(derive(master, label)?))
}

fn mac(key: &[u8]) -> Result<HmacSha256, Error> {
    // HMAC takes keys of any length; this never fails in practice.
    <HmacSha256 as Mac>::new_from_slice(key).map_err(|_| Error::InvalidKey)
}

fn derive(master: &[u8; KEY_LEN], label: &[u8]) -> Result<[u8; KEY_LEN], Error> {
    let mut m = mac(master)?;
    m.update(label);
    Ok(m.finalize().into_bytes().into())
}

#[cfg(test)]
mod tests {
    use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

    use super::*;

    #[test]
    fn regression_concurrent_first_opens_agree_on_one_key() {
        use std::sync::Arc;
        let store = Arc::new(InMemorySecureStore::default());
        let keys: Vec<_> = (0..8u64)
            .map(|seed| {
                let store = store.clone();
                std::thread::spawn(move || {
                    let platform = FakePlatform::new(seed);
                    *load_or_create_master(store.as_ref(), &platform).unwrap()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        let stored = store.get(KEY_NAME).unwrap().unwrap();
        assert!(keys.iter().all(|k| k.as_slice() == stored.as_slice()));
    }

    fn keys() -> (Keys, FakePlatform) {
        let p = FakePlatform::new(0);
        let k = Keys::load_or_create(&InMemorySecureStore::default(), &p).unwrap();
        (k, p)
    }

    #[test]
    fn sealed_values_open_only_with_the_same_context() {
        let (k, p) = keys();
        let blob = k.seal(&p, b"https://a.test/", b"history:1").unwrap();
        assert_eq!(k.open(&blob, b"history:1").unwrap(), b"https://a.test/");
        assert_eq!(k.open(&blob, b"history:2"), Err(Error::Corrupt));
        assert!(!blob.windows(6).any(|w| w == b"a.test"), "stored in clear");
    }

    #[test]
    fn tampered_or_truncated_values_are_rejected() {
        let (k, p) = keys();
        let mut blob = k.seal(&p, b"secret", b"c").unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 1;
        assert_eq!(k.open(&blob, b"c"), Err(Error::Corrupt));
        assert_eq!(k.open(&blob[..10], b"c"), Err(Error::Corrupt));
    }

    #[test]
    fn the_same_value_encrypts_differently_each_time() {
        let (k, p) = keys();
        assert_ne!(
            k.seal(&p, b"x", b"c").unwrap(),
            k.seal(&p, b"x", b"c").unwrap()
        );
    }

    #[test]
    fn the_master_key_is_created_once_and_reused() {
        let store = InMemorySecureStore::default();
        let p = FakePlatform::new(0);
        let a = Keys::load_or_create(&store, &p).unwrap();
        let b = Keys::load_or_create(&store, &p).unwrap();
        assert_eq!(
            a.index("https://a.test/").unwrap(),
            b.index("https://a.test/").unwrap()
        );
        let blob = a.seal(&p, b"v", b"c").unwrap();
        assert_eq!(b.open(&blob, b"c").unwrap(), b"v");
    }

    #[test]
    fn a_wrong_size_key_is_rejected() {
        let store = InMemorySecureStore::default();
        store.put(KEY_NAME, b"short").unwrap();
        assert!(matches!(
            Keys::load_or_create(&store, &FakePlatform::new(0)),
            Err(Error::InvalidKey)
        ));
    }

    #[test]
    fn index_depends_on_the_key() {
        let (a, _) = keys();
        let other = FakePlatform::new(99);
        let b = Keys::load_or_create(&InMemorySecureStore::default(), &other).unwrap();
        assert_ne!(
            a.index("https://a.test/").unwrap(),
            b.index("https://a.test/").unwrap()
        );
    }
}
