//! In-memory test doubles for every port. Enabled with the `fakes` feature.

mod webkit;

pub use webkit::SimulatedWebKitTarget;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    EngineCapabilities, EnginePort, PlatformPort, PortError, RuleFormat, RulePayload, SecureStore,
    ShieldsTarget, TabId,
};

/// A call recorded by [`FakeEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineCall {
    /// `open_tab` was called.
    Open {
        /// Tab id.
        id: TabId,
        /// Private flag.
        private: bool,
    },
    /// `close_tab` was called.
    Close(TabId),
    /// `load_url` was called.
    Load(TabId, String),
}

/// Engine fake that records calls and tracks open tabs.
#[derive(Debug, Default)]
pub struct FakeEngine {
    caps: EngineCapabilities,
    fail_loads: bool,
    open: Mutex<BTreeMap<TabId, bool>>,
    calls: Mutex<Vec<EngineCall>>,
}

impl FakeEngine {
    /// A fake reporting the given capabilities.
    pub fn with_capabilities(caps: EngineCapabilities) -> Self {
        Self {
            caps,
            ..Self::default()
        }
    }

    /// A fault-injection fake whose `load_url` always fails with
    /// [`PortError::Platform`]. Deliberately breaks the engine contract; use it
    /// only to test how the core handles engine failures.
    pub fn with_failing_loads(caps: EngineCapabilities) -> Self {
        Self {
            caps,
            fail_loads: true,
            ..Self::default()
        }
    }

    /// All calls received so far, in order.
    pub fn calls(&self) -> Vec<EngineCall> {
        lock(&self.calls).clone()
    }

    /// Ids of currently open tabs.
    pub fn open_tabs(&self) -> Vec<TabId> {
        lock(&self.open).keys().copied().collect()
    }
}

impl EnginePort for FakeEngine {
    fn capabilities(&self) -> EngineCapabilities {
        self.caps
    }

    fn open_tab(&self, id: TabId, private: bool) -> Result<(), PortError> {
        if private && !self.caps.private_sessions {
            return Err(PortError::Unsupported);
        }
        lock(&self.calls).push(EngineCall::Open { id, private });
        lock(&self.open).entry(id).or_insert(private);
        Ok(())
    }

    fn close_tab(&self, id: TabId) -> Result<(), PortError> {
        if lock(&self.open).remove(&id).is_none() {
            return Err(PortError::UnknownTab(id.0));
        }
        lock(&self.calls).push(EngineCall::Close(id));
        Ok(())
    }

    fn load_url(&self, id: TabId, url: &str) -> Result<(), PortError> {
        if !lock(&self.open).contains_key(&id) {
            return Err(PortError::UnknownTab(id.0));
        }
        if self.fail_loads {
            return Err(PortError::Platform("injected load failure".into()));
        }
        lock(&self.calls).push(EngineCall::Load(id, url.to_owned()));
        Ok(())
    }
}

/// Secure store fake backed by a `HashMap`.
#[derive(Debug, Default)]
pub struct InMemorySecureStore {
    items: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecureStore for InMemorySecureStore {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, PortError> {
        Ok(lock(&self.items).get(name).cloned())
    }

    fn put(&self, name: &str, value: &[u8]) -> Result<(), PortError> {
        lock(&self.items).insert(name.to_owned(), value.to_vec());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), PortError> {
        lock(&self.items).remove(name);
        Ok(())
    }
}

/// Platform fake with a manually advanced clock.
#[derive(Debug)]
pub struct FakePlatform {
    data_dir: PathBuf,
    online: bool,
    now_ms: AtomicU64,
}

impl FakePlatform {
    /// A fake that is online, at time `start_ms`, with data in `/fake/data`.
    pub fn new(start_ms: u64) -> Self {
        Self {
            data_dir: PathBuf::from("/fake/data"),
            online: true,
            now_ms: AtomicU64::new(start_ms),
        }
    }

    /// Move the clock forward.
    pub fn advance_ms(&self, ms: u64) {
        self.now_ms.fetch_add(ms, Ordering::SeqCst);
    }
}

impl PlatformPort for FakePlatform {
    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }

    fn is_online(&self) -> bool {
        self.online
    }

    fn now_unix_ms(&self) -> u64 {
        self.now_ms.load(Ordering::SeqCst)
    }
}

/// Shields target fake that stores the last applied payload.
#[derive(Debug)]
pub struct RecordingShieldsTarget {
    formats: Vec<RuleFormat>,
    applied: Mutex<Option<RulePayload>>,
}

impl RecordingShieldsTarget {
    /// A target accepting `formats`, most preferred first.
    pub fn new(formats: Vec<RuleFormat>) -> Self {
        Self {
            formats,
            applied: Mutex::new(None),
        }
    }

    /// The payload currently active, if any.
    pub fn applied(&self) -> Option<RulePayload> {
        lock(&self.applied).clone()
    }
}

impl ShieldsTarget for RecordingShieldsTarget {
    fn accepted_formats(&self) -> Vec<RuleFormat> {
        self.formats.clone()
    }

    fn apply(&self, payload: &RulePayload) -> Result<(), PortError> {
        if !self.formats.contains(&payload.format) {
            return Err(PortError::Unsupported);
        }
        *lock(&self.applied) = Some(payload.clone());
        Ok(())
    }
}

/// Lock a mutex, recovering the data if a previous holder panicked.
/// Fakes are test-only, so a poisoned lock should not hide the original failure.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
