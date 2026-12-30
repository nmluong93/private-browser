use std::collections::VecDeque;
use std::sync::Arc;

use pb_data::HistoryUpdate;

use pb_ports::{EngineEvent, EnginePort, EnginePrivacy, RulePayload, ShieldsTarget, TabId};
use pb_privacy::{
    AddressInput, FingerprintKeys, PrivacyPolicy, interpret_input, validate_page_url,
};
use pb_shields::{BlockingStrategy, PageScripts, ParamRules, SharedMatcher, SiteExceptions};
use pb_state::{BrowserState, Command, Effect};

use crate::Error;
use crate::https_fallback::{HttpsFallback, is_http};
use crate::inactive::TabUse;
use crate::permissions::Permissions;
use crate::recency::{DEFAULT_LIVE_TABS, Recency};
use crate::site_guard::SiteGuard;
use crate::stats::Stats;
use crate::videos::Videos;
use crate::zoom::Zoom;

/// The browser core: owns state, applies privacy policy and drives the engine.
pub struct Core {
    pub(crate) engine: Arc<dyn EnginePort>,
    pub(crate) shields_target: Arc<dyn ShieldsTarget>,
    pub(crate) policy: PrivacyPolicy,
    pub(crate) shields: BlockingStrategy,
    /// Current per-request rules. Shared so a network thread can match
    /// without locking the core, and still see rule updates.
    pub(crate) matcher: SharedMatcher,
    /// Declarative rules as compiled, before site exceptions are added, so
    /// exceptions can change without recompiling the lists.
    pub(crate) base_rules: Option<RulePayload>,
    pub(crate) exceptions: SiteExceptions,
    /// Version of the installed signed bundle, for anti-rollback.
    pub(crate) rules_version: Option<u64>,
    /// Lowest bundle version accepted, restored from the shell's records.
    pub(crate) rules_floor: u64,
    /// The installed bundle includes the cookie-banner lists.
    pub(crate) rules_cookie_banners: bool,
    /// Scriptlets from the installed bundle; `None` until one is installed.
    pub(crate) page_scripts: Option<PageScripts>,
    /// `$removeparam` rules from the installed bundle (ADR 0017).
    pub(crate) param_rules: Option<ParamRules>,
    /// The clean address `clean_link` sent each tab to, until that load
    /// ends, so a site that redirects back is let through instead of
    /// looping. Memory only.
    pub(crate) cleaned_links: VecDeque<(TabId, String)>,
    pub(crate) state: BrowserState,
    /// Visits from non-private tabs waiting for the shell to store them
    /// (see [`Core::take_history_updates`]). Bounded: the oldest are
    /// dropped if the shell falls behind.
    pub(crate) history: VecDeque<HistoryUpdate>,
    /// Session keys for fingerprinting noise; `None` until
    /// [`Core::start_fingerprinting`].
    pub(crate) fingerprint: Option<FingerprintKeys>,
    /// Upgraded loads and sites allowed over plain HTTP (ADR 0013).
    pub(crate) https: HttpsFallback,
    /// Known dangerous sites, and those opened anyway (ADR 0032).
    pub(crate) guard: SiteGuard,
    /// Site permissions and recent "not now"s (ADR 0015).
    pub(crate) permissions: Permissions,
    /// Light, dark or like the device.
    pub(crate) theme: crate::Theme,
    /// Tabs most recently active first (ADR 0021). Memory only.
    pub(crate) recency: Recency,
    /// Most live normal tabs; `0` means no budget (ADR 0021).
    pub(crate) live_tab_limit: usize,
    /// Blocked-request counts for the protection summary (ADR 0023).
    pub(crate) stats: Stats,
    /// The day each tab was last active (ADR 0024). Memory only.
    pub(crate) tab_use: TabUse,
    /// Page zoom per site (ADR 0026).
    pub(crate) zoom: Zoom,
    /// Videos found on open pages (ADR 0031). Memory only.
    pub(crate) videos: Videos,
}

/// Most history updates kept until the shell takes them.
pub const MAX_PENDING_HISTORY: usize = 256;

impl Core {
    /// Create a core for an engine and its shields target, and give the
    /// engine the policy's privacy settings.
    ///
    /// Fails if the engine cannot apply content blocking (an ad-free browser
    /// must not start without shields) or rejects the privacy settings.
    pub fn new(
        engine: Arc<dyn EnginePort>,
        shields_target: Arc<dyn ShieldsTarget>,
        policy: PrivacyPolicy,
    ) -> Result<Self, Error> {
        let shields =
            BlockingStrategy::select(engine.capabilities(), &shields_target.accepted_formats())?;
        engine.apply_privacy(engine_privacy(&policy))?;
        Ok(Self {
            engine,
            shields_target,
            policy,
            shields,
            matcher: SharedMatcher::default(),
            base_rules: None,
            exceptions: SiteExceptions::new(),
            rules_version: None,
            rules_floor: 0,
            rules_cookie_banners: false,
            page_scripts: None,
            param_rules: None,
            cleaned_links: VecDeque::new(),
            state: BrowserState::default(),
            history: VecDeque::new(),
            fingerprint: None,
            https: HttpsFallback::default(),
            guard: SiteGuard::default(),
            permissions: Permissions::default(),
            theme: crate::Theme::default(),
            recency: Recency::default(),
            live_tab_limit: DEFAULT_LIVE_TABS,
            stats: Stats::default(),
            tab_use: TabUse::default(),
            zoom: Zoom::default(),
            videos: Videos::default(),
        })
    }

    /// The privacy policy in force.
    pub fn policy(&self) -> &PrivacyPolicy {
        &self.policy
    }

    /// Change the privacy policy. The engine gets the new settings first; if
    /// it rejects them the old policy stays.
    pub fn set_policy(&mut self, policy: PrivacyPolicy) -> Result<(), Error> {
        self.engine.apply_privacy(engine_privacy(&policy))?;
        self.policy = policy;
        Ok(())
    }

    /// Current state snapshot for the UI to render. O(1): tabs are shared.
    pub fn snapshot(&self) -> BrowserState {
        self.state.clone()
    }

    /// Apply a user command and return the new snapshot.
    ///
    /// URLs are validated and rewritten by the privacy policy before they
    /// reach the state or the engine.
    ///
    /// The command is atomic: on any error (invalid command, rejected URL or
    /// engine failure) the state is unchanged, and a tab the engine opened
    /// for this command is closed again.
    ///
    /// Commands that close many tabs at once ([`Command::CloseAllPrivateTabs`],
    /// [`Command::CloseOtherTabs`], [`Command::CloseTabsToRight`],
    /// [`Command::CloseTabs`],
    /// [`Command::DiscardBackgroundTabs`]) first run the effects that can
    /// fail the command (showing the newly focused tab), then close tabs
    /// best effort: a tab the engine fails to close is still gone from the
    /// state, so the UI never keeps showing a private tab.
    pub fn dispatch(&mut self, cmd: Command) -> Result<BrowserState, Error> {
        if !self.cleaned_links.is_empty() {
            // Any other navigation in the tab ends the pending clean
            // address; the shell's own `Navigate` to it does not. Compared as
            // the shell sent it, before the core rewrites it.
            match &cmd {
                Command::Navigate { tab, url } | Command::NavigateFromPage { tab, url } => {
                    self.end_link_cleaning(*tab, Some(url));
                }
                Command::GoBack(tab) | Command::GoForward(tab) | Command::Reload(tab) => {
                    self.end_link_cleaning(*tab, None);
                }
                _ => {}
            }
        }
        // Muting needs an engine that can (ADR 0027): never show a muted
        // tab that still plays sound.
        if let Command::SetTabMuted { tab, muted: true } = &cmd
            && self.state.tab(*tab).is_some()
            && !self.engine.capabilities().tab_audio
        {
            return Err(pb_ports::PortError::Unsupported.into());
        }
        let (cmd, upgraded) = self.sanitize(cmd)?;
        // Which tab's load to track: the new tab's id is known once the
        // command is applied.
        let loads = match &cmd {
            Command::Navigate { tab, .. } | Command::NavigateFromPage { tab, .. } => {
                Some(Some(*tab))
            }
            Command::OpenTab { url: Some(_), .. } => Some(None),
            Command::GoBack(tab) | Command::GoForward(tab) => Some(Some(*tab)),
            _ => None,
        };
        let burn = matches!(cmd, Command::Burn);
        let activates = matches!(cmd, Command::ActivateTab(_));
        let bulk_close = matches!(
            cmd,
            Command::CloseAllPrivateTabs
                | Command::DiscardBackgroundTabs
                | Command::CloseOtherTabs(_)
                | Command::CloseTabsToRight(_)
                | Command::CloseTabs(_)
        );
        // Only closing commands can end the private session; skip the scan
        // for everything else (activate and navigate are per-keystroke hot).
        let closes = matches!(
            cmd,
            Command::CloseTab(_)
                | Command::CloseAllPrivateTabs
                | Command::CloseOtherTabs(_)
                | Command::CloseTabsToRight(_)
                | Command::CloseTabs(_)
        );
        let had_private = closes && self.state.tabs().iter().any(|t| t.private);
        let was_active = self.state.active();
        let mut next = self.state.clone();
        let mut effects = next.apply(cmd)?;
        // A tab became live: the budget may discard an older one after.
        // A sleeping background tab woken by a load (navigate, reload)
        // is not active, so it is named to keep it from the budget.
        let mut wakes = false;
        let mut woken = None;
        let mut views = Vec::new();
        let mut loads_url = Vec::new();
        for e in &effects {
            // A load sets the tab's URL now; the engine's `UrlChanged`
            // for the same URL then changes nothing.
            if let Effect::LoadUrl(id, _) = e {
                loads_url.push(*id);
            }
            if let Effect::OpenTab { id, .. } = e {
                wakes = true;
                views.push(*id);
                if Some(*id) != next.active() {
                    woken = Some(*id);
                }
            }
        }
        // Stored URLs (reopened, woken, restored tabs) are upgraded here.
        if !effects.is_empty() {
            self.upgrade_loads(&mut next, &mut effects)?;
            restore_view_settings(&next, &mut effects);
        }
        if burn {
            return self.finish_burn(next, &mut effects);
        }
        if bulk_close {
            let (closes, rest): (Vec<Effect>, Vec<Effect>) = effects
                .into_iter()
                .partition(|e| matches!(e, Effect::CloseTab(_)));
            self.run_all(rest)?;
            for close in closes {
                // Best effort, see above; the adapter contract makes this
                // fail only for tabs the engine no longer has.
                let _ = self.run(close);
            }
        } else {
            self.run_all(effects)?;
        }
        self.state = next;
        // New engine views start at 100%: give them their site's zoom.
        for tab in views {
            self.zoom.new_view(tab);
            // Best effort: the page still shows, at 100%.
            let _ = self.sync_zoom(tab);
        }
        for tab in loads_url {
            let _ = self.sync_zoom(tab);
        }
        self.recency.touch(self.state.active());
        // The tab left and the tab shown were both in use today.
        let today = self.stats.today();
        self.tab_use.touch(was_active, today);
        self.tab_use.touch(self.state.active(), today);
        if let Some(tab) = woken {
            self.recency.touch_background(tab);
        }
        if wakes {
            self.enforce_live_tab_limit(woken);
        }
        self.after_private_tabs_closed(had_private);
        if let Some(tab) = loads.map(|t| t.or(self.state.active())) {
            self.track_upgrade(tab, upgraded);
        }
        self.videos.prune(&self.state);
        if closes {
            self.recency.prune(&self.state);
            self.tab_use.prune(&self.state);
            self.https.prune(&self.state);
            self.zoom.prune(&self.state);
            if !self.cleaned_links.is_empty() {
                let state = &self.state;
                self.cleaned_links.retain(|(t, _)| state.tab(*t).is_some());
            }
        }
        // A tab that closed or left its site drops its "not now"s.
        // Switching tabs changes no URL (and is per-keystroke hot).
        if !activates {
            self.permissions.prune(&self.state);
        }
        Ok(self.snapshot())
    }

    /// Burn's effects: the first clear is the gate (on failure nothing
    /// changes), closes are best effort, and the last clear catches what
    /// pages wrote before closing. If that last clear fails the browser is
    /// still emptied, and [`Error::BurnIncomplete`] says to burn again.
    fn finish_burn(
        &mut self,
        next: BrowserState,
        effects: &mut Vec<Effect>,
    ) -> Result<BrowserState, Error> {
        let last = effects.pop();
        let mut rest = effects.drain(..);
        if let Some(gate) = rest.next() {
            self.run(gate)?;
        }
        for effect in rest {
            let _ = self.run(effect);
        }
        self.state = next;
        self.recency.clear();
        self.tab_use.clear();
        self.stats.reset();
        self.history = VecDeque::new();
        self.https.clear();
        self.guard.forget_opened();
        self.permissions.clear();
        self.zoom.clear();
        self.videos.clear();
        self.cleaned_links = VecDeque::new();
        self.rotate_fingerprint_keys();
        if let Some(last) = last {
            self.run(last).map_err(|_| Error::BurnIncomplete)?;
        }
        Ok(self.snapshot())
    }

    /// Erase everything ("Burn"): delete the engine's website data, close
    /// every tab and drop pending history. Website data is deleted first;
    /// if that fails nothing changes and the error is returned, so the user
    /// is never told data is gone when it is not. It is deleted again once
    /// the tabs are closed; if only that fails, the tabs are gone and
    /// [`Error::BurnIncomplete`] asks for another burn.
    ///
    /// Crash-safe order for the shell (ADR 0020): call
    /// [`pb_data::DataStore::begin_burn`] first, then this, then clear the
    /// history store ([`pb_data::DataStore::clear_history`]), delete the
    /// saved session, save the settings again (both written durably), and
    /// last call [`pb_data::DataStore::finish_burn`], only if every earlier
    /// step succeeded. On any failure keep the marker and tell the user;
    /// the next [`on_launch`](Self::on_launch) burns again. Store calls
    /// (`record`, `clear_history`, `forget_site`) all run on one serial
    /// queue, so a batch of visits taken before the burn cannot be written
    /// after it. Bookmarks and settings are kept, except remembered site
    /// permissions, which name visited sites (hence saving the settings
    /// again).
    pub fn burn(&mut self) -> Result<BrowserState, Error> {
        self.dispatch(Command::Burn)
    }

    /// Visits and late titles from non-private tabs since the last call,
    /// oldest first, for the shell to pass to
    /// [`pb_data::DataStore::record`] on a background thread. Private tabs
    /// never produce any.
    pub fn take_history_updates(&mut self) -> Vec<HistoryUpdate> {
        self.history.drain(..).collect()
    }

    /// Handle what the user typed in the address bar: load it in `tab`, or
    /// in a new tab (private if `private`) when `tab` is `None`. Web
    /// addresses are prepared like any navigation; other text is searched
    /// with the policy's search engine.
    pub fn submit_address_bar(
        &mut self,
        input: &str,
        tab: Option<TabId>,
        private: bool,
    ) -> Result<BrowserState, Error> {
        let url = match interpret_input(input, &self.policy)? {
            // Pass a typed `http://` address on as typed, so the upgrade
            // is tracked (and an allowed site stays on HTTP): ADR 0013.
            AddressInput::Url(_) if is_http(input.trim()) => input.trim().to_owned(),
            other => other.into_url(),
        };
        let cmd = match tab {
            Some(tab) => Command::Navigate { tab, url },
            None => Command::OpenTab {
                url: Some(url),
                private,
            },
        };
        self.dispatch(cmd)
    }

    /// Classify address-bar input without loading it, e.g. to show
    /// "Search" or "Go" while the user types. O(input length).
    pub fn classify_address_bar(&self, input: &str) -> Result<AddressInput, Error> {
        Ok(interpret_input(input, &self.policy)?)
    }

    /// Fold in something the engine reported. Returns whether the state
    /// changed, so the shell redraws only when needed.
    ///
    /// Event data is untrusted: URLs are checked with
    /// [`validate_page_url`] and titles are sanitized. Events for tabs that
    /// are gone are ignored.
    ///
    /// A finished load in a non-private tab queues a history visit; a
    /// title that arrives after the load queues a title update.
    pub fn handle_engine_event(&mut self, event: EngineEvent) -> bool {
        let event = self.classify_load(event);
        let tab = event.tab();
        self.videos.on_event(&event);
        // A load that ends without showing its page is not a visit.
        let shown = !self.state.tab(tab).is_some_and(|t| t.load_not_shown());
        let kind = match &event {
            EngineEvent::LoadFinished(_) if shown => Some(true),
            EngineEvent::TitleChanged { .. } => Some(false),
            _ => None,
        };
        let url_changed = matches!(
            event,
            EngineEvent::UrlChanged { .. } | EngineEvent::LoadingUrl { .. }
        ) || (!shown && matches!(event, EngineEvent::LoadFinished(_)));
        // Blocks in normal tabs count towards the protection summary;
        // nothing about private tabs is kept, not even a count.
        let blocked = match &event {
            EngineEvent::RequestsBlocked { count, .. } => Some(*count),
            _ => None,
        };
        let load_ended = matches!(
            event,
            EngineEvent::LoadFinished(_) | EngineEvent::LoadFailed { .. }
        );
        if !self.cleaned_links.is_empty() && load_ended {
            self.end_link_cleaning(tab, None);
        }
        let changed = self.state.apply_event(event, validate_page_url);
        if changed && url_changed {
            self.permissions.prune(&self.state);
            let _ = self.sync_zoom(tab);
        }
        if changed
            && let Some(n) = blocked
            && self.state.tab(tab).is_some_and(|t| !t.private)
        {
            self.stats.record(n);
        }
        if let (true, Some(new_visit)) = (changed, kind) {
            self.queue_history(tab, new_visit);
        }
        // Loading tabs are spared by the live-tab budget (ADR 0021); once
        // a load ends, one over the budget can sleep.
        if changed && load_ended && self.enforce_live_tab_limit(None) > 0 {
            return true;
        }
        changed
    }

    fn queue_history(&mut self, tab: TabId, new_visit: bool) {
        let Some(t) = self.state.tab(tab) else {
            return;
        };
        // A title while loading belongs to the visit queued at the end.
        // Error pages are not visits; nothing about a private tab is kept.
        if t.private || t.load_error.is_some() || (!new_visit && t.loading) {
            return;
        }
        let Some(url) = &t.url else {
            return;
        };
        if self.history.len() == MAX_PENDING_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(HistoryUpdate {
            url: url.clone(),
            title: t.title.clone(),
            new_visit,
        });
    }

    /// Free memory: drop the engine view of every background tab that is
    /// not private, keeping placeholders that reload when shown. Call on the
    /// platform's memory-pressure signal. Returns how many were discarded.
    pub fn on_memory_pressure(&mut self) -> Result<usize, Error> {
        let before = self.state.tabs().iter().filter(|t| t.discarded).count();
        let snap = self.dispatch(Command::DiscardBackgroundTabs)?;
        let after = snap.tabs().iter().filter(|t| t.discarded).count();
        Ok(after.saturating_sub(before))
    }

    /// Prepare every URL in the command. Also returns whether the page a
    /// navigation loads was upgraded from `http` (ADR 0013).
    fn sanitize(&self, cmd: Command) -> Result<(Command, bool), Error> {
        Ok(match cmd {
            Command::OpenTab {
                url: Some(url),
                private,
            } => {
                let p = self.prepare_url(&url, || private)?;
                let cmd = Command::OpenTab {
                    url: Some(p.url),
                    private,
                };
                (cmd, p.upgraded)
            }
            Command::Navigate { tab, url } => {
                let private = || self.state.tab(tab).is_some_and(|t| t.private);
                let p = self.prepare_url(&url, private)?;
                (Command::Navigate { tab, url: p.url }, p.upgraded)
            }
            Command::NavigateFromPage { tab, url } => {
                let private = || self.state.tab(tab).is_some_and(|t| t.private);
                let p = self.prepare_url(&url, private)?;
                (Command::NavigateFromPage { tab, url: p.url }, p.upgraded)
            }
            Command::RestoreTabs { mut tabs, active } => {
                // Placeholders keep `http` until they load, so the load
                // is upgraded (and tracked) like any other.
                for t in &mut tabs {
                    t.url = self.prepare_stored(&t.url)?;
                }
                (Command::RestoreTabs { tabs, active }, false)
            }
            other => (other, false),
        })
    }

    /// Run effects in order. If one fails, close any tab opened by an earlier
    /// effect of the same command, and switch back the mute and page-mode
    /// settings it changed on tabs that stay, so the engine matches the
    /// unchanged state.
    fn run_all(&self, effects: Vec<Effect>) -> Result<(), Error> {
        let mut opened = Vec::new();
        let mut switched = Vec::new();
        for effect in effects {
            let opens = match effect {
                Effect::OpenTab { id, .. } => Some(id),
                _ => None,
            };
            let switches = match effect {
                Effect::SetMuted(..) | Effect::SetDesktopMode(..) => Some(effect.clone()),
                _ => None,
            };
            if let Err(err) = self.run(effect) {
                // Best effort: the original error is the one to report.
                for undo in switched {
                    let _ = match undo {
                        Effect::SetMuted(id, m) if !opened.contains(&id) => {
                            self.engine.set_muted(id, !m)
                        }
                        Effect::SetDesktopMode(id, d) if !opened.contains(&id) => {
                            self.engine.set_desktop_mode(id, !d)
                        }
                        _ => Ok(()),
                    };
                }
                for id in opened {
                    let _ = self.engine.close_tab(id);
                }
                return Err(err);
            }
            opened.extend(opens);
            switched.extend(switches);
        }
        Ok(())
    }

    pub(crate) fn run(&self, effect: Effect) -> Result<(), Error> {
        let engine = &self.engine;
        match effect {
            Effect::ClearWebsiteData => engine.clear_website_data()?,
            Effect::OpenTab { id, private } => engine.open_tab(id, private)?,
            Effect::CloseTab(id) => engine.close_tab(id)?,
            Effect::LoadUrl(id, url) => engine.load_url(id, &url)?,
            Effect::GoBack(id) => engine.go_back(id)?,
            Effect::GoForward(id) => engine.go_forward(id)?,
            Effect::Reload(id) => engine.reload(id)?,
            Effect::Stop(id) => engine.stop(id)?,
            Effect::Find(id, request) => engine.find(id, &request)?,
            Effect::SetMuted(id, muted) => engine.set_muted(id, muted)?,
            Effect::SetDesktopMode(id, desktop) => engine.set_desktop_mode(id, desktop)?,
        }
        Ok(())
    }
}

/// A new view starts unmuted and in the default page mode: give a muted
/// or desktop-mode tab its settings right after the view opens and before
/// its page loads, so autoplay stays silent and the first page is the
/// desktop one.
fn restore_view_settings(state: &BrowserState, effects: &mut Vec<Effect>) {
    let settings = |id: TabId| {
        state
            .tab(id)
            .map_or((false, false), |t| (t.muted, t.desktop_mode))
    };
    if !effects
        .iter()
        .any(|e| matches!(e, Effect::OpenTab { id, .. } if settings(*id) != (false, false)))
    {
        return;
    }
    let mut out = Vec::with_capacity(effects.len() + 2);
    for e in effects.drain(..) {
        let opened = match &e {
            Effect::OpenTab { id, .. } => Some(*id),
            _ => None,
        };
        out.push(e);
        if let Some(id) = opened {
            let (muted, desktop) = settings(id);
            if muted {
                out.push(Effect::SetMuted(id, true));
            }
            if desktop {
                out.push(Effect::SetDesktopMode(id, true));
            }
        }
    }
    *effects = out;
}

/// The part of the policy the engine enforces itself.
fn engine_privacy(policy: &PrivacyPolicy) -> EnginePrivacy {
    EnginePrivacy {
        block_third_party_cookies: policy.block_third_party_cookies,
        send_gpc: policy.send_gpc,
        https_only: policy.https_only,
    }
}
