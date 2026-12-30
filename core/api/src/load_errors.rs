//! Failed page loads: the error page the UI shows, and the HTTPS-only
//! fallback that lets the user load one site over plain HTTP (ADR 0013).

use pb_ports::{EngineEvent, LoadError, TabId};
use pb_privacy::{PrivacyPolicy, prepare_navigation, site_host};
use pb_state::{BrowserState, Command, Effect, Tab};

use crate::https_fallback::is_http;
use crate::{Core, Error, SiteGuard};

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
    /// Close the warning; the page the user came from is still open behind
    /// it ([`Command::Stop`]).
    ReturnToPage,
    /// Open a site known to be dangerous, for the rest of the session
    /// ([`Core::open_dangerous_site`]). Never the primary action.
    OpenDangerousSite,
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
            // Nothing of the site was loaded: a page the user came from is
            // still there, and "back" would go one step too far.
            LoadError::DangerousSite => (
                if tab.page_url().is_some() {
                    ErrorAction::ReturnToPage
                } else {
                    ErrorAction::CloseTab
                },
                Some(ErrorAction::OpenDangerousSite),
            ),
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
        // The page behind the error page is on screen again until the new
        // one shows, so its address is too.
        let result = self.dispatch(Command::NavigateFromPage { tab, url });
        if result.is_err() && added {
            self.https.disallow(&host, private);
        }
        result
    }

    /// Open the page behind a [`LoadError::DangerousSite`] warning, and stop
    /// warning about that host in this kind of tab (private or not) until
    /// the app exits, Burn, or the private session ends. The choice is never
    /// saved. Only the user may trigger this, from the warning's
    /// [`ErrorAction::OpenDangerousSite`].
    ///
    /// Fails with [`Error::NoSiteWarning`] when the tab shows no warning.
    pub fn open_dangerous_site(&mut self, tab: TabId) -> Result<BrowserState, Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if t.load_error != Some(LoadError::DangerousSite) {
            return Err(Error::NoSiteWarning);
        }
        let url = t.url.clone().ok_or(Error::NoSiteWarning)?;
        let host = site_host(&url).ok_or(Error::NoSiteWarning)?;
        let private = t.private;
        let added = self.guard.open(host.clone(), private);
        let result = self.dispatch(Command::NavigateFromPage { tab, url });
        if result.is_err() && added {
            self.guard.close(&host, private);
        }
        result
    }

    /// The handle adapters ask before every main-page load.
    pub fn site_guard(&self) -> SiteGuard {
        self.guard.clone()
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
                url: self.clean_params(prepare_navigation(url, &lenient)?, ""),
                upgraded: false,
            });
        }
        Ok(Prepared {
            url: self.clean_params(prepare_navigation(url, &self.policy)?, ""),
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
    #[inline(never)] // cold: keep `dispatch` small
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
                next.replace_load_url(id, &p.url);
                self.https.note_load(id, Some(p.url.clone()));
                *url = p.url;
            }
        }
        Ok(())
    }

    /// After a command succeeded: remember whether the page `tab` now
    /// loads was upgraded.
    #[inline(never)] // cold: keep `dispatch` small
    pub(crate) fn track_upgrade(&mut self, tab: Option<TabId>, upgraded: bool) {
        let Some(tab) = tab else { return };
        let url = if upgraded {
            self.state
                .tab(tab)
                .and_then(|t| t.loading_url())
                .map(str::to_owned)
        } else {
            None
        };
        self.https.note_load(tab, url);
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
                if self
                    .state
                    .tab(tab)
                    .is_some_and(|t| t.load_error.is_none() && !t.load_not_shown()) =>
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
}
