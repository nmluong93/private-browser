//! Failed page loads: the error page the UI shows, and the HTTPS-only
//! fallback that lets the user load one site over plain HTTP (ADR 0013).

use std::collections::{HashMap, VecDeque};

use pb_ports::{EngineEvent, LoadError, TabId};
use pb_privacy::{PrivacyPolicy, prepare_navigation, site_host};
use pb_state::{BrowserState, Command, Effect, Tab};

use crate::{Core, Error};

/// Most sites the user can allow over plain HTTP in one session; the
/// oldest choice is forgotten first.
pub const MAX_HTTP_SITES: usize = 64;

/// What the user can do on an error page. The shell shows `primary` as
/// the highlighted button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    /// Load the page again ([`Command::Reload`]).
    Retry,
    /// Go back to the previous page ([`Command::GoBack`]).
    GoBack,
    /// Close the tab; offered when there is no page to go back to.
    CloseTab,
    /// Load the site over plain HTTP for the rest of the session
    /// ([`Core::continue_over_http`]). Never the primary action.
    ContinueOverHttp,
}

/// The error page for a tab whose last load failed. Carries codes only;
/// the shell picks the words from its string resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorPage {
    /// What went wrong.
    pub error: LoadError,
    /// The highlighted action: always the safe one.
    pub primary: ErrorAction,
    /// A second, plain action, if any.
    pub secondary: Option<ErrorAction>,
}

impl ErrorPage {
    fn for_tab(tab: &Tab) -> Option<Self> {
        let error = tab.load_error?;
        let leave = if tab.can_go_back {
            ErrorAction::GoBack
        } else {
            ErrorAction::CloseTab
        };
        let back = tab.can_go_back.then_some(ErrorAction::GoBack);
        let (primary, secondary) = match error {
            // Plain HTTP is a weaker choice, so it is never highlighted.
            LoadError::HttpsUnavailable => (leave, Some(ErrorAction::ContinueOverHttp)),
            // A broken secure connection may be an attack: no way to
            // ignore it, only to leave or try again later.
            LoadError::InsecureConnection => (leave, Some(ErrorAction::Retry)),
            LoadError::Offline
            | LoadError::HostNotFound
            | LoadError::ConnectionFailed
            | LoadError::TimedOut
            | LoadError::Other => (ErrorAction::Retry, back),
        };
        Some(Self {
            error,
            primary,
            secondary,
        })
    }
}

/// Session-only memory for the HTTPS-only fallback. Nothing here is ever
/// saved: allowing plain HTTP lasts until the app exits, Burn, or (for
/// private tabs) the end of the private session.
#[derive(Default)]
pub(crate) struct HttpsFallback {
    /// Tabs whose current load the core upgraded from `http`, with the
    /// URL it loaded. At most one entry per open tab.
    upgraded: HashMap<TabId, String>,
    /// Sites (as [`site_host`]) the user chose to load over plain HTTP,
    /// and whether the choice was made in a private tab. Oldest first,
    /// at most [`MAX_HTTP_SITES`].
    allowed: VecDeque<(String, bool)>,
}

impl HttpsFallback {
    fn is_allowed(&self, host: &str, private: bool) -> bool {
        self.allowed.iter().any(|(h, p)| *p == private && h == host)
    }

    /// Returns whether the site was newly added.
    fn allow(&mut self, host: String, private: bool) -> bool {
        if self.is_allowed(&host, private) {
            return false;
        }
        if self.allowed.len() == MAX_HTTP_SITES {
            self.allowed.pop_front();
        }
        self.allowed.push_back((host, private));
        true
    }

    fn disallow(&mut self, host: &str, private: bool) {
        self.allowed.retain(|(h, p)| !(*p == private && h == host));
    }

    /// Forget what private tabs allowed (the private session ended).
    pub(crate) fn forget_private(&mut self) {
        self.allowed.retain(|(_, private)| !private);
    }

    /// Forget everything (Burn).
    pub(crate) fn clear(&mut self) {
        self.upgraded = HashMap::new();
        self.allowed = VecDeque::new();
    }

    /// Record which page `tab` now loads, if the core upgraded it.
    fn note_load(&mut self, tab: TabId, upgraded: Option<String>) {
        match upgraded {
            Some(url) => {
                self.upgraded.insert(tab, url);
            }
            // Skip hashing in the common case: nothing was upgraded.
            None if self.upgraded.is_empty() => {}
            None => {
                self.upgraded.remove(&tab);
            }
        }
    }

    /// Whether any tab's load is being tracked.
    pub(crate) fn tracks_any(&self) -> bool {
        !self.upgraded.is_empty()
    }

    /// Drop entries for tabs that are gone, so no closed tab's URL stays
    /// in memory. The map is small: only tabs whose current load was
    /// upgraded and has not finished.
    fn prune(&mut self, state: &BrowserState) {
        if !self.upgraded.is_empty() {
            self.upgraded.retain(|id, _| state.tab(*id).is_some());
        }
    }

    /// Whether this failure means the upgraded page has no working HTTPS:
    /// the tab still shows the URL the core upgraded (no redirect
    /// answered), and the failure is one that plain HTTP might not have.
    fn https_unavailable(&self, tab: &Tab, error: LoadError) -> bool {
        let retryable = matches!(
            error,
            LoadError::ConnectionFailed
                | LoadError::TimedOut
                | LoadError::InsecureConnection
                | LoadError::Other
        );
        retryable
            && self
                .upgraded
                .get(&tab.id)
                .is_some_and(|url| tab.url.as_ref() == Some(url))
    }
}

/// Whether `url` starts with the `http:` scheme (any case).
pub(crate) fn is_http(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("http:"))
}

/// How the core will load a URL: the prepared URL, and whether it was
/// upgraded from `http` (so a failure may offer plain HTTP).
pub(crate) struct Prepared {
    pub(crate) url: String,
    pub(crate) upgraded: bool,
}

impl Core {
    /// The error page to show for `tab`, or `None` when its last load did
    /// not fail. O(1).
    pub fn error_page(&self, tab: TabId) -> Option<ErrorPage> {
        self.state.tab(tab).and_then(ErrorPage::for_tab)
    }

    /// Load the page that failed with [`LoadError::HttpsUnavailable`] over
    /// plain HTTP, and keep loading that site over HTTP in this kind of
    /// tab (private or not) until the app exits, Burn, or the private
    /// session ends. The choice is never saved. Only the user may trigger
    /// this, from the error page's [`ErrorAction::ContinueOverHttp`].
    ///
    /// Fails with [`Error::NoHttpFallback`] when the tab's last load did
    /// not fail that way.
    pub fn continue_over_http(&mut self, tab: TabId) -> Result<BrowserState, Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if t.load_error != Some(LoadError::HttpsUnavailable) {
            return Err(Error::NoHttpFallback);
        }
        let https = t.url.as_deref().ok_or(Error::NoHttpFallback)?;
        let rest = https.strip_prefix("https:").ok_or(Error::NoHttpFallback)?;
        let host = site_host(https).ok_or(Error::NoHttpFallback)?;
        let private = t.private;
        let url = format!("http:{rest}");
        let added = self.https.allow(host.clone(), private);
        let result = self.dispatch(Command::Navigate { tab, url });
        if result.is_err() && added {
            self.https.disallow(&host, private);
        }
        result
    }

    /// Validate and rewrite a URL for a tab of this kind: like
    /// [`prepare_navigation`], except that a site the user allowed over
    /// plain HTTP is not upgraded. `private` says whether the tab is
    /// private; it is only asked for plain-HTTP URLs, keeping the usual
    /// path free of a tab lookup.
    pub(crate) fn prepare_url(
        &self,
        url: &str,
        private: impl FnOnce() -> bool,
    ) -> Result<Prepared, Error> {
        let http = self.policy.https_only && is_http(url.trim_start());
        if http
            && let Some(host) = site_host(url.trim())
            && !self.https.allowed.is_empty()
            && self.https.is_allowed(&host, private())
        {
            let lenient = PrivacyPolicy {
                https_only: false,
                ..self.policy
            };
            return Ok(Prepared {
                url: prepare_navigation(url, &lenient)?,
                upgraded: false,
            });
        }
        Ok(Prepared {
            url: prepare_navigation(url, &self.policy)?,
            upgraded: http,
        })
    }

    /// Validate a URL that was stored (saved session, restored tab)
    /// without upgrading it: the upgrade happens when the tab loads, in
    /// [`Core::upgrade_loads`], so it can be tracked.
    pub(crate) fn prepare_stored(&self, url: &str) -> Result<String, Error> {
        let keep_scheme = PrivacyPolicy {
            https_only: false,
            ..self.policy
        };
        Ok(prepare_navigation(url, &keep_scheme)?)
    }

    /// Upgrade every plain-HTTP load in `effects` that the user did not
    /// allow, in the effects and in `next`. Commands that load a stored
    /// URL (reopen a closed tab, wake a discarded or restored tab) do not
    /// pass through `sanitize`; this keeps them from loading plain HTTP
    /// without the user's choice. Each upgrade is remembered at once: if
    /// the command then fails, the entry is harmless (it only matches
    /// while the tab shows that URL) and is pruned with the tab.
    pub(crate) fn upgrade_loads(
        &mut self,
        next: &mut BrowserState,
        effects: &mut [Effect],
    ) -> Result<(), Error> {
        if !self.policy.https_only {
            return Ok(());
        }
        for effect in effects.iter_mut() {
            let Effect::LoadUrl(id, url) = effect else {
                continue;
            };
            if !is_http(url) {
                continue;
            }
            let id = *id;
            let p = self.prepare_url(url, || next.tab(id).is_some_and(|t| t.private))?;
            if p.upgraded {
                let shown = EngineEvent::UrlChanged {
                    tab: id,
                    url: p.url.clone(),
                };
                next.apply_event(shown, |u| Some(u.to_owned()));
                self.https.note_load(id, Some(p.url.clone()));
                *url = p.url;
            }
        }
        Ok(())
    }

    /// After a command succeeded: remember whether the page `tab` now
    /// loads was upgraded, and drop entries for closed tabs.
    pub(crate) fn track_upgrade(&mut self, tab: Option<TabId>, upgraded: bool) {
        if let Some(tab) = tab {
            let url = if upgraded {
                self.state.tab(tab).and_then(|t| t.url.clone())
            } else {
                None
            };
            self.https.note_load(tab, url);
        }
        self.https.prune(&self.state);
    }

    /// Turn a connection failure of a page the core upgraded into
    /// [`LoadError::HttpsUnavailable`], and forget the upgrade once the
    /// page loads.
    pub(crate) fn classify_load(&mut self, event: EngineEvent) -> EngineEvent {
        match event {
            EngineEvent::LoadFailed { tab, error }
                if self
                    .state
                    .tab(tab)
                    .is_some_and(|t| self.https.https_unavailable(t, error)) =>
            {
                EngineEvent::LoadFailed {
                    tab,
                    error: LoadError::HttpsUnavailable,
                }
            }
            // A finished page answered over HTTPS. Engines that also
            // finish a failed load keep the upgrade, so Retry still falls
            // back.
            EngineEvent::LoadFinished(tab)
                if self.state.tab(tab).is_some_and(|t| t.load_error.is_none()) =>
            {
                self.https.note_load(tab, None);
                event
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use pb_ports::RuleFormat;
    use pb_ports::fakes::{FakeEngine, RecordingShieldsTarget};
    use pb_ports::{EngineCapabilities, EngineEvent};

    use super::*;

    fn core(engine: FakeEngine) -> Core {
        let target = Arc::new(RecordingShieldsTarget::new(vec![
            RuleFormat::PerRequestMatcher,
        ]));
        Core::new(Arc::new(engine), target, PrivacyPolicy::default()).unwrap()
    }

    fn caps() -> EngineCapabilities {
        EngineCapabilities {
            per_request_blocking: true,
            private_sessions: true,
            ..EngineCapabilities::default()
        }
    }

    #[test]
    fn regression_closing_a_tab_forgets_its_upgraded_url() {
        let mut core = core(FakeEngine::with_capabilities(caps()));
        let open = |core: &mut Core, url: &str, private| {
            core.dispatch(Command::OpenTab {
                url: Some(url.into()),
                private,
            })
            .unwrap()
            .active()
            .unwrap()
        };
        let keep = open(&mut core, "https://a.example/", false);
        let private = open(&mut core, "http://secret.example/", true);
        assert_eq!(core.https.upgraded.len(), 1);
        core.dispatch(Command::CloseTab(private)).unwrap();
        assert!(core.https.upgraded.is_empty(), "closed tab's URL kept");
        assert!(core.state.tab(keep).is_some());
    }

    #[test]
    fn a_continue_the_engine_refuses_leaves_the_site_upgraded() {
        let mut core = core(FakeEngine::with_failing_loads(caps()));
        let tab = core
            .dispatch(Command::OpenTab {
                url: None,
                private: false,
            })
            .unwrap()
            .active()
            .unwrap();
        core.handle_engine_event(EngineEvent::UrlChanged {
            tab,
            url: "https://old.example/".into(),
        });
        core.handle_engine_event(EngineEvent::LoadFailed {
            tab,
            error: LoadError::HttpsUnavailable,
        });
        assert!(core.continue_over_http(tab).is_err());
        assert!(!core.https.is_allowed("old.example", false));
        // The error page is still there to try again.
        assert_eq!(
            core.error_page(tab).map(|p| p.error),
            Some(LoadError::HttpsUnavailable)
        );
    }

    #[test]
    fn allowed_sites_are_bounded_and_oldest_go_first() {
        let mut f = HttpsFallback::default();
        for i in 0..=MAX_HTTP_SITES {
            assert!(f.allow(format!("s{i}.test"), false));
        }
        assert_eq!(f.allowed.len(), MAX_HTTP_SITES);
        assert!(!f.is_allowed("s0.test", false));
        assert!(f.is_allowed(&format!("s{MAX_HTTP_SITES}.test"), false));
    }

    #[test]
    fn private_and_normal_choices_are_kept_apart() {
        let mut f = HttpsFallback::default();
        f.allow("a.test".into(), true);
        assert!(!f.is_allowed("a.test", false));
        f.allow("b.test".into(), false);
        f.forget_private();
        assert!(!f.is_allowed("a.test", true));
        assert!(f.is_allowed("b.test", false));
    }

    #[test]
    fn allowing_twice_adds_once() {
        let mut f = HttpsFallback::default();
        assert!(f.allow("a.test".into(), false));
        assert!(!f.allow("a.test".into(), false));
        assert_eq!(f.allowed.len(), 1);
    }
}
