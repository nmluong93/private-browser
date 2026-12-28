//! In-memory test doubles for every port. Enabled with the `fakes` feature.

mod gecko;
mod webkit;

pub use gecko::SimulatedGeckoTarget;
pub use webkit::SimulatedWebKitTarget;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::{
    EngineCapabilities, EnginePort, EnginePrivacy, PlatformPort, PortError, RuleFormat,
    RulePayload, SecureStore, ShieldsTarget, TabId,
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
    /// `go_back` was called.
    Back(TabId),
    /// `go_forward` was called.
    Forward(TabId),
    /// `reload` was called.
    Reload(TabId),
    /// `stop` was called.
    Stop(TabId),
    /// `clear_website_data` was called.
    ClearWebsiteData,
    /// `clear_site_data` was called for this site.
    ClearSiteData(String),
    /// `find` was called.
    Find(TabId, crate::FindRequest),
    /// `set_zoom` was called.
    SetZoom(TabId, u16),
    /// `set_muted` was called.
    SetMuted(TabId, bool),
    /// `set_desktop_mode` was called.
    SetDesktopMode(TabId, bool),
}

/// What the fake engine knows about one tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeTab {
    /// Opened as private.
    pub private: bool,
    /// Pages visited, oldest first.
    pub history: Vec<String>,
    /// Index of the current page in `history`.
    pub current: Option<usize>,
    /// Page zoom set by `set_zoom`; `None` is the engine's 100%.
    pub zoom: Option<u16>,
    /// Muted by `set_muted`.
    pub muted: bool,
    /// Asking for desktop pages (`set_desktop_mode`).
    pub desktop: bool,
}

impl FakeTab {
    /// URL of the current page.
    pub fn url(&self) -> Option<&str> {
        self.current
            .and_then(|i| self.history.get(i))
            .map(String::as_str)
    }

    /// A back navigation is possible.
    pub fn can_go_back(&self) -> bool {
        self.current.is_some_and(|i| i > 0)
    }

    /// A forward navigation is possible.
    pub fn can_go_forward(&self) -> bool {
        self.current.is_some_and(|i| i + 1 < self.history.len())
    }
}

/// Engine fake that records calls and simulates tabs with history, like a
/// real engine: loading a page drops forward history; back and forward
/// move through it.
#[derive(Debug, Default)]
pub struct FakeEngine {
    caps: EngineCapabilities,
    fail_loads: AtomicBool,
    fail_closes: bool,
    fail_clears: bool,
    no_zoom: bool,
    tabs: Mutex<BTreeMap<TabId, FakeTab>>,
    calls: Mutex<Vec<EngineCall>>,
    privacy: Mutex<Option<EnginePrivacy>>,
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
            fail_loads: AtomicBool::new(true),
            ..Self::default()
        }
    }

    /// Start or stop failing every `load_url` with [`PortError::Platform`],
    /// to fail one step of a longer scenario.
    pub fn set_failing_loads(&self, fail: bool) {
        self.fail_loads.store(fail, Ordering::Relaxed);
    }

    /// A fault-injection fake whose `clear_website_data` always fails with
    /// [`PortError::Platform`], as when the OS refuses to delete the store.
    pub fn with_failing_clears(caps: EngineCapabilities) -> Self {
        Self {
            caps,
            fail_clears: true,
            ..Self::default()
        }
    }

    /// A fake of an engine that cannot zoom pages: `set_zoom` on an open
    /// tab returns [`PortError::Unsupported`] (allowed by the contract).
    pub fn without_page_zoom(caps: EngineCapabilities) -> Self {
        Self {
            caps,
            no_zoom: true,
            ..Self::default()
        }
    }

    /// A fault-injection fake whose `close_tab` always fails with
    /// [`PortError::Platform`] and keeps the tab. Breaks the engine
    /// contract; use it only to test failure handling.
    pub fn with_failing_closes(caps: EngineCapabilities) -> Self {
        Self {
            caps,
            fail_closes: true,
            ..Self::default()
        }
    }

    /// All calls received so far, in order.
    pub fn calls(&self) -> Vec<EngineCall> {
        lock(&self.calls).clone()
    }

    /// Ids of currently open tabs.
    pub fn open_tabs(&self) -> Vec<TabId> {
        lock(&self.tabs).keys().copied().collect()
    }

    /// The engine's view of one tab.
    pub fn tab(&self, id: TabId) -> Option<FakeTab> {
        lock(&self.tabs).get(&id).cloned()
    }

    /// Privacy settings last applied.
    pub fn privacy(&self) -> Option<EnginePrivacy> {
        *lock(&self.privacy)
    }

    fn with_tab(
        &self,
        id: TabId,
        call: EngineCall,
        f: impl FnOnce(&mut FakeTab),
    ) -> Result<(), PortError> {
        let mut tabs = lock(&self.tabs);
        let tab = tabs.get_mut(&id).ok_or(PortError::UnknownTab(id.0))?;
        f(tab);
        lock(&self.calls).push(call);
        Ok(())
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
        lock(&self.tabs).entry(id).or_insert(FakeTab {
            private,
            ..FakeTab::default()
        });
        Ok(())
    }

    fn close_tab(&self, id: TabId) -> Result<(), PortError> {
        if self.fail_closes {
            return Err(PortError::Platform("injected close failure".into()));
        }
        if lock(&self.tabs).remove(&id).is_none() {
            return Err(PortError::UnknownTab(id.0));
        }
        lock(&self.calls).push(EngineCall::Close(id));
        Ok(())
    }

    fn load_url(&self, id: TabId, url: &str) -> Result<(), PortError> {
        if !lock(&self.tabs).contains_key(&id) {
            return Err(PortError::UnknownTab(id.0));
        }
        if self.fail_loads.load(Ordering::Relaxed) {
            return Err(PortError::Platform("injected load failure".into()));
        }
        self.with_tab(id, EngineCall::Load(id, url.to_owned()), |t| {
            let keep = t.current.map_or(0, |i| i + 1);
            t.history.truncate(keep);
            t.history.push(url.to_owned());
            t.current = Some(t.history.len() - 1);
        })
    }

    fn go_back(&self, id: TabId) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::Back(id), |t| {
            if t.can_go_back() {
                t.current = t.current.map(|i| i - 1);
            }
        })
    }

    fn go_forward(&self, id: TabId) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::Forward(id), |t| {
            if t.can_go_forward() {
                t.current = t.current.map(|i| i + 1);
            }
        })
    }

    fn reload(&self, id: TabId) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::Reload(id), |_| {})
    }

    fn stop(&self, id: TabId) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::Stop(id), |_| {})
    }

    fn apply_privacy(&self, settings: EnginePrivacy) -> Result<(), PortError> {
        *lock(&self.privacy) = Some(settings);
        Ok(())
    }

    fn clear_website_data(&self) -> Result<(), PortError> {
        lock(&self.calls).push(EngineCall::ClearWebsiteData);
        if self.fail_clears {
            return Err(PortError::Platform("clear failed".into()));
        }
        Ok(())
    }

    fn clear_site_data(&self, site: &str) -> Result<(), PortError> {
        lock(&self.calls).push(EngineCall::ClearSiteData(site.to_owned()));
        if self.fail_clears {
            return Err(PortError::Platform("clear failed".into()));
        }
        Ok(())
    }

    fn find(&self, id: TabId, request: &crate::FindRequest) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::Find(id, request.clone()), |_| {})
    }

    fn set_zoom(&self, id: TabId, percent: u16) -> Result<(), PortError> {
        if self.no_zoom {
            lock(&self.tabs)
                .get(&id)
                .ok_or(PortError::UnknownTab(id.0))?;
            return Err(PortError::Unsupported);
        }
        self.with_tab(id, EngineCall::SetZoom(id, percent), |t| {
            t.zoom = Some(percent);
        })
    }

    fn set_muted(&self, id: TabId, muted: bool) -> Result<(), PortError> {
        if !self.caps.tab_audio {
            lock(&self.tabs)
                .get(&id)
                .ok_or(PortError::UnknownTab(id.0))?;
            return Err(PortError::Unsupported);
        }
        self.with_tab(id, EngineCall::SetMuted(id, muted), |t| t.muted = muted)
    }

    fn set_desktop_mode(&self, id: TabId, desktop: bool) -> Result<(), PortError> {
        self.with_tab(id, EngineCall::SetDesktopMode(id, desktop), |t| {
            t.desktop = desktop;
        })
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

/// Platform fake with a manually advanced clock and seeded, deterministic
/// "random" bytes (never use it for real keys).
#[derive(Debug)]
pub struct FakePlatform {
    data_dir: PathBuf,
    online: bool,
    now_ms: AtomicU64,
    rng: AtomicU64,
}

impl FakePlatform {
    /// A fake that is online, at time `start_ms`, with data in `/fake/data`.
    pub fn new(start_ms: u64) -> Self {
        Self {
            data_dir: PathBuf::from("/fake/data"),
            online: true,
            now_ms: AtomicU64::new(start_ms),
            rng: AtomicU64::new(0x9E37_79B9_7F4A_7C15 ^ start_ms),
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

    fn fill_random(&self, buf: &mut [u8]) -> Result<(), PortError> {
        for chunk in buf.chunks_mut(8) {
            // splitmix64: deterministic, well spread, test-only.
            let mut z = self
                .rng
                .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::SeqCst)
                .wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            chunk.copy_from_slice(&z.to_le_bytes()[..chunk.len()]);
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_engine_history_behaves_like_a_browser() {
        let e = FakeEngine::default();
        let id = TabId(1);
        e.open_tab(id, false).unwrap();
        for u in [
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
        ] {
            e.load_url(id, u).unwrap();
        }
        e.go_back(id).unwrap();
        e.go_back(id).unwrap();
        let t = e.tab(id).unwrap();
        assert_eq!(t.url(), Some("https://a.example/"));
        assert!(!t.can_go_back() && t.can_go_forward());

        e.load_url(id, "https://d.example/").unwrap();
        let t = e.tab(id).unwrap();
        assert_eq!(t.history, vec!["https://a.example/", "https://d.example/"]);
        assert!(
            t.can_go_back() && !t.can_go_forward(),
            "loading drops forward history"
        );
    }

    #[test]
    fn fake_engine_remembers_privacy_settings() {
        let e = FakeEngine::default();
        assert_eq!(e.privacy(), None);
        let s = EnginePrivacy {
            block_third_party_cookies: true,
            send_gpc: false,
            https_only: true,
        };
        e.apply_privacy(s).unwrap();
        assert_eq!(e.privacy(), Some(s));
    }
}
