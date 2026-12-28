#![forbid(unsafe_code)]
//! Encrypted session and settings files (ADR 0010).

use std::sync::Arc;

use pb_api as api;

use crate::BrowserError;
use crate::data::{PlatformAdapter, PlatformBridge, SecureStoreAdapter, SecureStoreBridge};

/// What a sealed file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SealedFileKind {
    /// The saved session (open tabs).
    Session,
    /// The settings file.
    Settings,
}

impl From<SealedFileKind> for api::SealedKind {
    fn from(k: SealedFileKind) -> Self {
        match k {
            SealedFileKind::Session => Self::Session,
            SealedFileKind::Settings => Self::Settings,
        }
    }
}

/// Encrypts the session and settings files before the shell writes them,
/// and decrypts them after it reads them. Cheap to open: it does not open
/// the history database.
#[derive(uniffi::Object)]
pub struct FileSealer {
    inner: api::FileSealer,
}

#[uniffi::export]
impl FileSealer {
    /// A sealer using the data master key in `secrets` (created on first
    /// use).
    #[uniffi::constructor]
    pub fn open(
        secrets: Arc<dyn SecureStoreAdapter>,
        platform: Arc<dyn PlatformAdapter>,
    ) -> Result<Arc<Self>, BrowserError> {
        let inner = api::FileSealer::open(
            &SecureStoreBridge(secrets),
            Arc::new(PlatformBridge(platform)),
        )
        .map_err(api::Error::from)?;
        Ok(Arc::new(Self { inner }))
    }

    /// Encrypt `plain` (from `export_session` or `export_settings`).
    pub fn seal(&self, kind: SealedFileKind, plain: Vec<u8>) -> Result<Vec<u8>, BrowserError> {
        Ok(self
            .inner
            .seal(kind.into(), &plain)
            .map_err(api::Error::from)?)
    }

    /// Decrypt a file written by [`seal`](Self::seal) with the same kind.
    /// A changed, swapped or foreign file is refused; treat it as missing.
    pub fn unseal(&self, kind: SealedFileKind, file: Vec<u8>) -> Result<Vec<u8>, BrowserError> {
        Ok(self
            .inner
            .unseal(kind.into(), &file)
            .map_err(api::Error::from)?)
    }
}

/// Whether `file` is sealed, to tell it from an old plain file once.
#[uniffi::export]
pub fn is_sealed_file(file: Vec<u8>) -> bool {
    api::FileSealer::is_sealed(&file)
}
