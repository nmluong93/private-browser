#![forbid(unsafe_code)]
//! The objects shells hold: the browser core, compiled rules and the
//! per-request matcher.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use pb_api::{self as api, BlockingStrategy, Core, FilterList, RequestInfo, TabId};

use crate::adapters::{EngineBridge, ShieldsBridge};
use crate::{
    AddressKind, BlockingKind, BrowserCommand, BrowserError, BrowserSnapshot, EngineAdapter,
    EngineEventInfo, HistoryUpdateInfo, PolicyInfo, ResourceKind, ShieldsAdapter,
    ShieldsStatusInfo,
};

/// Engine events kept while the core is busy, at most. Older ones are
/// dropped first; later events (load finished, new URL) supersede them.
const MAX_QUEUED_EVENTS: usize = 1_024;

/// The browser core. Methods do no I/O or compiling and are safe to call
/// from the UI thread, except [`compile_rules`](Self::compile_rules). Calls
/// that reach an adapter take as long as the adapter: adapters must return
/// quickly and do slow work (such as compiling content rules) in the
/// background.
///
/// Adapters may call back into the core from inside an adapter method (an
/// engine often reports "load started" synchronously from `load_url`):
/// [`handle_engine_event`](Self::handle_engine_event) never waits for the
/// core; while it is busy, events are queued and applied before the busy
/// call returns, or by the next call.
#[derive(uniffi::Object)]
pub struct BrowserCore {
    core: Mutex<Core>,
    inbox: Mutex<VecDeque<api::EngineEvent>>,
    /// Constant, as the engine's capabilities are.
    strategy: BlockingStrategy,
}

#[uniffi::export]
impl BrowserCore {
    /// Start the core for an engine. Fails if the engine can apply no
    /// content blocking or rejects the privacy settings.
    #[uniffi::constructor]
    pub fn new(
        engine: Arc<dyn EngineAdapter>,
        shields: Arc<dyn ShieldsAdapter>,
        policy: PolicyInfo,
    ) -> Result<Arc<Self>, BrowserError> {
        let core = Core::new(
            Arc::new(EngineBridge(engine)),
            Arc::new(ShieldsBridge(shields)),
            policy.into(),
        )?;
        Ok(Arc::new(Self {
            strategy: core.blocking_strategy(),
            core: Mutex::new(core),
            inbox: Mutex::new(VecDeque::new()),
        }))
    }

    /// Visits from normal tabs since the last call, for
    /// `BrowserData::record` on a background thread. Call after load
    /// events; private tabs never produce any.
    pub fn take_history_updates(&self) -> Vec<HistoryUpdateInfo> {
        self.lock()
            .take_history_updates()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// The state to render.
    pub fn snapshot(&self) -> BrowserSnapshot {
        BrowserSnapshot::from(&self.lock().snapshot())
    }

    /// Apply a user action; returns the new state.
    pub fn dispatch(&self, command: BrowserCommand) -> Result<BrowserSnapshot, BrowserError> {
        Ok(BrowserSnapshot::from(
            &self.lock().dispatch(command.into())?,
        ))
    }

    /// Load what the user typed, in `tab` or in a new tab.
    pub fn submit_address_bar(
        &self,
        input: String,
        tab: Option<u64>,
        private: bool,
    ) -> Result<BrowserSnapshot, BrowserError> {
        let snap = self
            .lock()
            .submit_address_bar(&input, tab.map(TabId), private)?;
        Ok(BrowserSnapshot::from(&snap))
    }

    /// What the address bar would do with `input`, for "Go"/"Search" hints.
    pub fn classify_address_bar(&self, input: String) -> Result<AddressKind, BrowserError> {
        Ok(self.lock().classify_address_bar(&input)?.into())
    }

    /// Report an engine event. Returns whether the UI should redraw. Never
    /// blocks on a busy core (see the type's docs).
    pub fn handle_engine_event(&self, event: EngineEventInfo) -> bool {
        let event = event.into();
        match self.core.try_lock() {
            Ok(mut core) => {
                let changed = drain(&mut core, &self.inbox);
                core.handle_engine_event(event) || changed
            }
            Err(TryLockError::Poisoned(p)) => {
                let mut core = p.into_inner();
                let changed = drain(&mut core, &self.inbox);
                core.handle_engine_event(event) || changed
            }
            Err(TryLockError::WouldBlock) => {
                let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
                if inbox.len() == MAX_QUEUED_EVENTS {
                    inbox.pop_front();
                }
                inbox.push_back(event);
                // The busy call applies it; the shell redraws after that call.
                true
            }
        }
    }

    /// Free memory on the platform's memory-pressure signal. Returns how
    /// many tabs were discarded.
    pub fn on_memory_pressure(&self) -> Result<u32, BrowserError> {
        let n = self.lock().on_memory_pressure()?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// The privacy settings in force.
    pub fn policy(&self) -> PolicyInfo {
        (*self.lock().policy()).into()
    }

    /// Change the privacy settings.
    pub fn set_policy(&self, policy: PolicyInfo) -> Result<(), BrowserError> {
        Ok(self.lock().set_policy(policy.into())?)
    }

    /// Turn shields on or off for the site in a normal tab.
    pub fn set_site_shields(&self, tab: u64, enabled: bool) -> Result<(), BrowserError> {
        Ok(self.lock().set_site_shields(TabId(tab), enabled)?)
    }

    /// What the shields badge shows for a tab.
    pub fn shields_status(&self, tab: u64) -> Option<ShieldsStatusInfo> {
        self.lock().shields_status(TabId(tab)).map(Into::into)
    }

    /// How blocking reaches this engine.
    pub fn blocking_kind(&self) -> BlockingKind {
        self.lock().blocking_strategy().into()
    }

    /// Compile filter lists for this engine. Slow (up to seconds): call it
    /// on a background thread. The core stays usable meanwhile; pass the
    /// result to [`install_rules`](Self::install_rules).
    pub fn compile_rules(&self, lists: Vec<String>) -> Result<Arc<CompiledRules>, BrowserError> {
        // Never touches the core: queued events must not run, and call the
        // engine, on the compiling thread.
        compile_rules_for(self.strategy, lists)
    }

    /// Verify a downloaded filter-list bundle against the app's trusted
    /// public keys (32 bytes each) and compile it. Slow: call it on a
    /// background thread, then [`install_rules`](Self::install_rules).
    /// Refuses a bundle that is unsigned, signed by another key, malformed,
    /// or not newer than the installed one; the rules in force stay.
    pub fn compile_bundle(
        &self,
        bundle: Vec<u8>,
        trusted_keys: Vec<Vec<u8>>,
    ) -> Result<Arc<CompiledRules>, BrowserError> {
        let request = self.lock().bundle_request();
        let keys = trusted_keys
            .iter()
            .map(|k| <[u8; 32]>::try_from(k.as_slice()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| api::Error::from(api::ShieldsError::InvalidTrustedKey))?;
        let keys = api::TrustedKeys::new(&keys).map_err(api::Error::from)?;
        let compiled = api::compile_bundle(&request, &bundle, &keys)?;
        Ok(Arc::new(CompiledRules {
            compiled: Mutex::new(Some(Rules::Bundle(Box::new(compiled)))),
        }))
    }

    /// The user changed a setting that picks lists (cookie banners): compile
    /// the saved bundle again and install it.
    pub fn rules_need_rebuild(&self) -> bool {
        self.lock().rules_need_rebuild()
    }

    /// Version of the signed bundle in force; save it with the bundle.
    pub fn rules_version(&self) -> Option<u64> {
        self.lock().rules_version()
    }

    /// At launch, before installing the saved bundle: the version saved
    /// with it. Older bundles are refused from then on.
    pub fn restore_rules_version(&self, version: u64) {
        self.lock().restore_rules_version(version);
    }

    /// Make compiled rules active. Cheap for per-request engines; for
    /// declarative engines it hands the rules to the shields adapter.
    pub fn install_rules(&self, rules: Arc<CompiledRules>) -> Result<(), BrowserError> {
        let compiled = rules
            .compiled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or(BrowserError::RulesAlreadyUsed)?;
        let mut core = self.lock();
        match compiled {
            Rules::Lists(c) => core.install_rules(c)?,
            Rules::Bundle(b) => core.install_bundle(*b)?,
        }
        Ok(())
    }

    /// For per-request engines: a matcher the network thread uses without
    /// going through the core. It follows rule and site-shields updates.
    pub fn request_matcher(&self) -> Option<Arc<RequestMatcher>> {
        self.lock()
            .request_matcher()
            .map(|shared| Arc::new(RequestMatcher { shared }))
    }

    /// For engines that get element hiding from the core (per-request
    /// engines and Gecko, whose compiled rules cannot hide elements): a
    /// handle the content script's thread uses for `page_cosmetics` and
    /// `generic_cosmetics`. `None` for WebKit. On Gecko its blocking
    /// answers always allow; the engine blocks requests itself.
    pub fn cosmetic_matcher(&self) -> Option<Arc<RequestMatcher>> {
        self.lock()
            .cosmetic_matcher()
            .map(|shared| Arc::new(RequestMatcher { shared }))
    }

    /// Settings as bytes for backup or sync.
    pub fn export_settings(&self) -> Vec<u8> {
        self.lock().export_settings()
    }

    /// Whether importing these settings would turn a protection off, so
    /// the shell asks the user first.
    pub fn settings_weaken_privacy(&self, bytes: Vec<u8>) -> Result<bool, BrowserError> {
        let settings = api::Settings::from_bytes(&bytes)?;
        Ok(settings.policy.is_weaker_than(self.lock().policy()))
    }

    /// Whether importing these settings would keep history for less time,
    /// so the next expiry deletes pages: the shell confirms first.
    pub fn settings_shorten_history(&self, bytes: Vec<u8>) -> Result<bool, BrowserError> {
        let settings = api::Settings::from_bytes(&bytes)?;
        Ok(settings
            .policy
            .shortens_history_retention(self.lock().policy()))
    }

    /// Whether switching to `policy` would keep history for less time, so
    /// the settings screen confirms before applying it.
    pub fn policy_shortens_history(&self, policy: PolicyInfo) -> bool {
        api::PrivacyPolicy::from(policy).shortens_history_retention(self.lock().policy())
    }

    /// Apply exported settings; nothing changes if they are invalid.
    pub fn import_settings(&self, bytes: Vec<u8>) -> Result<PolicyInfo, BrowserError> {
        Ok(self.lock().import_settings(&bytes)?.policy.into())
    }

    /// The normal tabs as bytes to save; private tabs are never included.
    pub fn export_session(&self) -> Vec<u8> {
        self.lock().export_session()
    }

    /// Restore saved tabs; only the focused one loads.
    pub fn restore_session(&self, bytes: Vec<u8>) -> Result<BrowserSnapshot, BrowserError> {
        Ok(BrowserSnapshot::from(&self.lock().restore_session(&bytes)?))
    }
}

impl BrowserCore {
    /// The core, with queued events applied first. When the guard drops,
    /// events queued during the call are applied too.
    pub(crate) fn lock(&self) -> CoreGuard<'_> {
        // A panic cannot leave `Core` half-updated: commands build the next
        // state aside and swap it in at the end.
        let mut core = self.core.lock().unwrap_or_else(PoisonError::into_inner);
        drain(&mut core, &self.inbox);
        CoreGuard {
            core,
            inbox: &self.inbox,
        }
    }
}

/// Apply queued events. Returns whether any changed the state.
fn drain(core: &mut Core, inbox: &Mutex<VecDeque<api::EngineEvent>>) -> bool {
    let mut changed = false;
    loop {
        // Take one at a time so the inbox lock is never held while the core
        // works, and adapters queueing from other threads never wait long.
        let next = inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some(event) = next else { return changed };
        changed |= core.handle_engine_event(event);
    }
}

pub(crate) struct CoreGuard<'a> {
    core: MutexGuard<'a, Core>,
    inbox: &'a Mutex<VecDeque<api::EngineEvent>>,
}

impl std::ops::Deref for CoreGuard<'_> {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.core
    }
}

impl std::ops::DerefMut for CoreGuard<'_> {
    fn deref_mut(&mut self) -> &mut Core {
        &mut self.core
    }
}

impl Drop for CoreGuard<'_> {
    fn drop(&mut self) {
        drain(&mut self.core, self.inbox);
    }
}

fn compile_rules_for(
    strategy: BlockingStrategy,
    lists: Vec<String>,
) -> Result<Arc<CompiledRules>, BrowserError> {
    let lists = lists
        .into_iter()
        .map(FilterList::new)
        .collect::<Result<Vec<_>, _>>()
        .map_err(api::Error::from)?;
    let compiled = api::compile(strategy, lists).map_err(api::Error::from)?;
    Ok(Arc::new(CompiledRules {
        compiled: Mutex::new(Some(Rules::Lists(compiled))),
    }))
}

/// Rules from lists shipped in the app, or from a verified bundle.
enum Rules {
    Lists(api::Compiled),
    Bundle(Box<api::CompiledBundle>),
}

/// Filter lists compiled for one engine, installed once with
/// [`BrowserCore::install_rules`].
#[derive(uniffi::Object)]
pub struct CompiledRules {
    compiled: Mutex<Option<Rules>>,
}

/// Decides network requests for per-request engines, on any thread.
#[derive(uniffi::Object)]
pub struct RequestMatcher {
    pub(crate) shared: api::SharedMatcher,
}

#[uniffi::export]
impl RequestMatcher {
    /// Whether to block a request for `url` made by the page at `page_url`.
    /// True for redirected requests too; engines that can serve a
    /// stand-in use [`decide`](Self::decide) instead.
    pub fn should_block(&self, url: String, page_url: String, kind: ResourceKind) -> bool {
        let request = RequestInfo::new(url, page_url, kind.into());
        self.shared.decide(&request).blocks()
    }

    /// When a page starts loading: the stylesheet hiding its site's ad
    /// elements (inject it at document start), and a handle for
    /// [`generic_cosmetics`](Self::generic_cosmetics).
    pub fn page_cosmetics(&self, page_url: String) -> Arc<PageCosmetics> {
        Arc::new(PageCosmetics {
            inner: self.shared.page_cosmetics(&page_url),
            page_url,
        })
    }

    /// As the page adds elements: a stylesheet hiding those whose class or
    /// id names match generic rules. Pass the names the content script
    /// found since the last call; at most 4,096 of each are used.
    pub fn generic_cosmetics(
        &self,
        page: Arc<PageCosmetics>,
        classes: Vec<String>,
        ids: Vec<String>,
    ) -> String {
        self.shared
            .generic_cosmetics(&page.page_url, &page.inner, &classes, &ids)
    }
}

/// Cosmetic filtering state for one page load, from
/// [`RequestMatcher::page_cosmetics`].
#[derive(uniffi::Object)]
pub struct PageCosmetics {
    inner: api::PageCosmetics,
    page_url: String,
}

#[uniffi::export]
impl PageCosmetics {
    /// CSS to inject at document start; empty when nothing is hidden.
    /// Each call copies the stylesheet across the boundary: call it once
    /// per page load and keep the result.
    pub fn hide_css(&self) -> String {
        self.inner.hide_css.clone()
    }

    /// Rules CSS cannot express, as a JSON list for the content script
    /// (`[]` when there are none). Each has a `selector`, a list of steps
    /// such as `{"type":"has-text","arg":"Sponsored"}`, and maybe an
    /// `action`; without one, matching elements are hidden.
    pub fn procedural_rules(&self) -> String {
        format!("[{}]", self.inner.procedural.join(","))
    }

    /// Look for ads that cover the page and ask
    /// `RequestMatcher::is_ad_overlay` about them.
    pub fn overlays(&self) -> bool {
        self.inner.overlays
    }

    /// Generic rules are off for this page: skip collecting names.
    pub fn generic_hide_off(&self) -> bool {
        self.inner.generic_hide_off
    }
}
