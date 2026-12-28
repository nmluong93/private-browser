#![forbid(unsafe_code)]
//! Encrypted history and bookmarks for shells: the `BrowserData` object
//! and the secure-store and platform adapters it needs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use pb_api::{self as api, DataStore, PlatformPort, PortError, SecureStore};

use crate::{AdapterError, BrowserError};

/// The platform's secret store (Keychain, Android Keystore), implemented by
/// the shell. Same contract as the core's `SecureStore`: values survive
/// restarts, never leave the device and are never logged.
#[uniffi::export(with_foreign)]
pub trait SecureStoreAdapter: Send + Sync {
    /// The value stored under `name`, if any.
    fn get(&self, name: String) -> Result<Option<Vec<u8>>, AdapterError>;
    /// Store `value` under `name`, replacing any earlier value.
    fn put(&self, name: String, value: Vec<u8>) -> Result<(), AdapterError>;
    /// Remove `name`; succeeds when it is not there.
    fn delete(&self, name: String) -> Result<(), AdapterError>;
}

/// Platform services, implemented by the shell. Same contract as the
/// core's `PlatformPort`.
#[uniffi::export(with_foreign)]
pub trait PlatformAdapter: Send + Sync {
    /// The app's private data directory.
    fn data_dir(&self) -> String;
    /// Whether the device has a network connection.
    fn is_online(&self) -> bool;
    /// Wall-clock time, in milliseconds since the Unix epoch.
    fn now_unix_ms(&self) -> u64;
    /// `len` bytes from the OS cryptographic random generator
    /// (`SecRandomCopyBytes`, `SecureRandom`), or an error. Never a
    /// non-cryptographic generator.
    fn random_bytes(&self, len: u32) -> Result<Vec<u8>, AdapterError>;
}

pub(crate) struct SecureStoreBridge(pub(crate) Arc<dyn SecureStoreAdapter>);

impl SecureStore for SecureStoreBridge {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, PortError> {
        Ok(self.0.get(name.to_owned())?)
    }

    fn put(&self, name: &str, value: &[u8]) -> Result<(), PortError> {
        Ok(self.0.put(name.to_owned(), value.to_vec())?)
    }

    fn delete(&self, name: &str) -> Result<(), PortError> {
        Ok(self.0.delete(name.to_owned())?)
    }
}

pub(crate) struct PlatformBridge(pub(crate) Arc<dyn PlatformAdapter>);

impl PlatformPort for PlatformBridge {
    fn data_dir(&self) -> PathBuf {
        PathBuf::from(self.0.data_dir())
    }

    fn is_online(&self) -> bool {
        self.0.is_online()
    }

    fn now_unix_ms(&self) -> u64 {
        self.0.now_unix_ms()
    }

    fn fill_random(&self, buf: &mut [u8]) -> Result<(), PortError> {
        let len = u32::try_from(buf.len()).map_err(|_| PortError::Unsupported)?;
        let bytes = self.0.random_bytes(len)?;
        // A short or long answer breaks the contract: refuse it rather
        // than use partly random key or nonce material.
        if bytes.len() != buf.len() {
            return Err(PortError::Platform("random_bytes: wrong length".into()));
        }
        buf.copy_from_slice(&bytes);
        Ok(())
    }
}

/// A page to add to history, as returned by
/// `BrowserCore::take_history_updates`.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryUpdateInfo {
    /// Page URL.
    pub url: String,
    /// Page title, if known.
    pub title: Option<String>,
    /// A new visit (`true`) or only a title change (`false`).
    pub new_visit: bool,
}

/// A page in history.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryEntryInfo {
    /// Page URL.
    pub url: String,
    /// Page title, if known.
    pub title: Option<String>,
    /// Number of visits.
    pub visits: u32,
    /// Last visit, milliseconds since the Unix epoch.
    pub last_visit_ms: u64,
}

/// A bookmark.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BookmarkInfo {
    /// Page URL.
    pub url: String,
    /// Title, if any.
    pub title: Option<String>,
    /// When it was added, milliseconds since the Unix epoch, to the hour.
    pub created_ms: u64,
    /// Its folder's id, `None` at the top level.
    pub folder: Option<u64>,
}

/// An address-bar suggestion.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SuggestionInfo {
    /// Page URL.
    pub url: String,
    /// Page title, if known.
    pub title: Option<String>,
    /// The page is bookmarked.
    pub bookmarked: bool,
}

// URLs and titles are user data: Debug output shows the type only.
macro_rules! opaque_debug {
    ($($t:ty),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        }
    )*};
}
opaque_debug!(
    HistoryUpdateInfo,
    HistoryEntryInfo,
    BookmarkInfo,
    SuggestionInfo
);

impl From<api::HistoryUpdate> for HistoryUpdateInfo {
    fn from(u: api::HistoryUpdate) -> Self {
        Self {
            url: u.url,
            title: u.title,
            new_visit: u.new_visit,
        }
    }
}

impl From<HistoryUpdateInfo> for api::HistoryUpdate {
    fn from(u: HistoryUpdateInfo) -> Self {
        Self {
            url: u.url,
            title: u.title,
            new_visit: u.new_visit,
        }
    }
}

/// Encrypted history and bookmarks, and address-bar suggestions from them.
///
/// Every method may touch the disk, except [`suggest`](Self::suggest) once
/// [`warm_up`](Self::warm_up) has run: call the others from a background
/// thread. Data from private tabs never comes here.
#[derive(uniffi::Object)]
pub struct BrowserData {
    /// `None` once an erase started.
    store: Mutex<Option<DataStore>>,
    path: PathBuf,
    secrets: Arc<dyn SecureStoreAdapter>,
}

#[uniffi::export]
impl BrowserData {
    /// Open or create the store at `path`, with its key in `secrets`.
    #[uniffi::constructor]
    pub fn open(
        path: String,
        secrets: Arc<dyn SecureStoreAdapter>,
        platform: Arc<dyn PlatformAdapter>,
    ) -> Result<Arc<Self>, BrowserError> {
        let store = DataStore::open(
            Path::new(&path),
            &SecureStoreBridge(secrets.clone()),
            Arc::new(PlatformBridge(platform)),
        )
        .map_err(api::Error::from)?;
        Ok(Arc::new(Self {
            store: Mutex::new(Some(store)),
            path: PathBuf::from(path),
            secrets,
        }))
    }

    /// Build the suggestions index (background thread, after launch).
    pub fn warm_up(&self) -> Result<(), BrowserError> {
        self.call(DataStore::warm_up)
    }

    /// Rewrite the file so row placement and the log no longer hint at
    /// when pages were visited (ADR 0016). Background thread, once a day:
    /// at launch when a day has passed, and from the daily background-task
    /// scheduler while the app stays open.
    pub fn compact(&self) -> Result<(), BrowserError> {
        self.call(DataStore::compact)
    }

    /// Store visits from `BrowserCore::take_history_updates`.
    pub fn record(&self, updates: Vec<HistoryUpdateInfo>) -> Result<(), BrowserError> {
        let updates: Vec<api::HistoryUpdate> = updates.into_iter().map(Into::into).collect();
        self.call(|s| s.record(&updates))
    }

    /// History, most recent first, one page at a time.
    pub fn history(&self, limit: u32, offset: u32) -> Result<Vec<HistoryEntryInfo>, BrowserError> {
        let entries = self.call(|s| s.history(to_usize(limit), to_usize(offset)))?;
        Ok(entries
            .into_iter()
            .map(|e| HistoryEntryInfo {
                url: e.url,
                title: e.title,
                visits: e.visits,
                last_visit_ms: e.last_visit_ms,
            })
            .collect())
    }

    /// Remove one page from history.
    pub fn delete_history(&self, url: String) -> Result<(), BrowserError> {
        self.call(|s| s.delete_history(&url))
    }

    /// Remove all history; bookmarks stay. Part of Burn.
    pub fn clear_history(&self) -> Result<(), BrowserError> {
        self.call(DataStore::clear_history)
    }

    /// "Erase all data": delete the key, then the database files, including
    /// bookmarks. Afterwards every other call fails; open a new
    /// `BrowserData`. If it fails part way, call it again: it returns `Ok`
    /// only once nothing is left.
    pub fn erase(&self) -> Result<(), BrowserError> {
        let secrets = SecureStoreBridge(self.secrets.clone());
        let result = match self.lock().take() {
            Some(store) => store.erase(&secrets),
            None => DataStore::erase_at(&self.path, &secrets),
        };
        Ok(result.map_err(api::Error::from)?)
    }

    /// Add a bookmark, or rename it if it exists.
    pub fn add_bookmark(&self, url: String, title: Option<String>) -> Result<(), BrowserError> {
        self.call(|s| s.add_bookmark(&url, title.as_deref()))
    }

    /// Remove a bookmark. Returns whether there was one.
    pub fn remove_bookmark(&self, url: String) -> Result<bool, BrowserError> {
        self.call(|s| s.remove_bookmark(&url))
    }

    /// Whether `url` is bookmarked.
    pub fn is_bookmarked(&self, url: String) -> Result<bool, BrowserError> {
        self.call(|s| s.is_bookmarked(&url))
    }

    /// All bookmarks in every folder, newest first. Decrypts every
    /// bookmark: for folder views use `bookmarks_in`.
    pub fn bookmarks(&self) -> Result<Vec<BookmarkInfo>, BrowserError> {
        let marks = self.call(|s| s.bookmarks())?;
        Ok(marks
            .into_iter()
            .map(crate::bookmarks::bookmark_info)
            .collect())
    }

    /// Suggestions for address-bar input, best first. Safe on the UI
    /// thread: it never waits. While the store is busy (warming up or
    /// writing) it returns no suggestions; the next keystroke tries again.
    pub fn suggest(&self, input: String, limit: u32) -> Result<Vec<SuggestionInfo>, BrowserError> {
        let mut guard = match self.store.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(Vec::new()),
        };
        let store = guard.as_mut().ok_or_else(erased)?;
        if !store.is_warm() {
            return Ok(Vec::new());
        }
        let found = store
            .suggest(&input, to_usize(limit))
            .map_err(api::Error::from)?;
        Ok(found
            .into_iter()
            .map(|s| SuggestionInfo {
                url: s.url,
                title: s.title,
                bookmarked: s.bookmarked,
            })
            .collect())
    }
}

impl BrowserData {
    pub(crate) fn call<T>(
        &self,
        f: impl FnOnce(&mut DataStore) -> Result<T, api::StoreError>,
    ) -> Result<T, BrowserError> {
        let mut guard = self.lock();
        let store = guard.as_mut().ok_or_else(erased)?;
        Ok(f(store).map_err(api::Error::from)?)
    }

    fn lock(&self) -> MutexGuard<'_, Option<DataStore>> {
        // A panic while holding the lock leaves SQLite consistent (every
        // write is a transaction), so the store stays usable.
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn erased() -> BrowserError {
    BrowserError::Storage {
        reason: "erased".into(),
    }
}

fn to_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}
