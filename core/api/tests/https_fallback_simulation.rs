//! Random browsing sessions against the HTTPS-only fallback (ADR 0013):
//! whatever the user and the engine do, plain HTTP needs the user's
//! choice.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, Error, ErrorAction, LoadError, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use proptest::prelude::*;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::PerRequest;
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

fn open(b: &mut Browser, url: &str, private: bool) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap()
        .active()
        .unwrap()
}

#[derive(Debug, Clone)]
enum Step {
    Open {
        site: usize,
        http: bool,
        private: bool,
    },
    Type {
        tab: usize,
        site: usize,
        http: bool,
    },
    Redirect {
        tab: usize,
        site: usize,
    },
    Fail {
        tab: usize,
        error: LoadError,
    },
    Finish {
        tab: usize,
    },
    Tap {
        tab: usize,
        secondary: bool,
    },
    Close {
        tab: usize,
    },
    Activate {
        tab: usize,
    },
    Reopen,
    MemoryPressure,
    ClosePrivate,
    Burn,
}

fn error() -> impl Strategy<Value = LoadError> {
    prop_oneof![
        Just(LoadError::Offline),
        Just(LoadError::HostNotFound),
        Just(LoadError::ConnectionFailed),
        Just(LoadError::TimedOut),
        Just(LoadError::InsecureConnection),
        Just(LoadError::Other),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let tab = 0..6usize;
    let site = 0..4usize;
    prop_oneof![
        3 => (site.clone(), any::<bool>(), any::<bool>())
            .prop_map(|(site, http, private)| Step::Open { site, http, private }),
        2 => (tab.clone(), site.clone(), any::<bool>())
            .prop_map(|(tab, site, http)| Step::Type { tab, site, http }),
        1 => (tab.clone(), site).prop_map(|(tab, site)| Step::Redirect { tab, site }),
        3 => (tab.clone(), error()).prop_map(|(tab, error)| Step::Fail { tab, error }),
        1 => tab.clone().prop_map(|tab| Step::Finish { tab }),
        3 => (tab.clone(), any::<bool>()).prop_map(|(tab, secondary)| Step::Tap { tab, secondary }),
        1 => tab.clone().prop_map(|tab| Step::Close { tab }),
        1 => tab.prop_map(|tab| Step::Activate { tab }),
        1 => Just(Step::Reopen),
        1 => Just(Step::MemoryPressure),
        1 => Just(Step::ClosePrivate),
        1 => Just(Step::Burn),
    ]
}

/// Tap an error-page button the way a shell would.
fn tap(b: &mut Browser, tab: TabId, action: ErrorAction) -> Result<(), Error> {
    match action {
        ErrorAction::Retry => b.core.dispatch(Command::Reload(tab)).map(drop),
        ErrorAction::GoBack => b.core.dispatch(Command::GoBack(tab)).map(drop),
        ErrorAction::CloseTab => b.core.dispatch(Command::CloseTab(tab)).map(drop),
        ErrorAction::ContinueOverHttp => b.core.continue_over_http(tab).map(drop),
        // This web has no dangerous sites.
        ErrorAction::ReturnToPage | ErrorAction::OpenDangerousSite => Err(Error::NoSiteWarning),
    }
}

/// The site number in `scheme://siteN.example/`.
fn site_of(url: &str, scheme: &str) -> Option<usize> {
    let rest = url.strip_prefix(scheme)?.strip_prefix("://site")?;
    rest.chars().next()?.to_digit(10).map(|d| d as usize)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Whatever the user and the engine do, the engine is only ever asked
    /// to load plain HTTP for a site the user chose it for, in that kind
    /// of tab, this session; it is never the highlighted button; and
    /// failed pages never reach history.
    #[test]
    fn plain_http_needs_the_users_choice_in_random_sessions(
        steps in prop::collection::vec(step(), 1..50),
    ) {
        let mut b = browser();
        // Model of what the user allowed: (site, private).
        let mut allowed: Vec<(usize, bool)> = Vec::new();
        let mut seen_calls = 0;
        for s in &steps {
            let snap = b.core.snapshot();
            let pick = |i: usize| snap.tabs().get(i).cloned();
            let scheme = |http: bool| if http { "http" } else { "https" };
            match *s {
                Step::Open { site, http, private } => {
                    open(&mut b, &format!("{}://site{site}.example/", scheme(http)), private);
                }
                Step::Type { tab, site, http } => {
                    let Some(t) = pick(tab) else { continue };
                    let typed = format!("{}://site{site}.example/", scheme(http));
                    b.core.submit_address_bar(&typed, Some(t.id), false).unwrap();
                }
                Step::Redirect { tab, site } => {
                    let Some(t) = pick(tab) else { continue };
                    b.core.handle_engine_event(EngineEvent::UrlChanged {
                        tab: t.id,
                        url: format!("http://site{site}.example/"),
                    });
                }
                Step::Fail { tab, error } => {
                    let Some(t) = pick(tab) else { continue };
                    b.core.handle_engine_event(EngineEvent::LoadFailed { tab: t.id, error });
                }
                Step::Finish { tab } => {
                    let Some(t) = pick(tab) else { continue };
                    b.core.handle_engine_event(EngineEvent::LoadFinished(t.id));
                }
                Step::Tap { tab, secondary } => {
                    let Some(t) = pick(tab) else { continue };
                    let Some(page) = b.core.error_page(t.id) else { continue };
                    prop_assert_ne!(page.primary, ErrorAction::ContinueOverHttp);
                    let action = if secondary { page.secondary } else { Some(page.primary) };
                    let Some(action) = action else { continue };
                    if action == ErrorAction::GoBack {
                        prop_assert!(t.can_go_back, "GoBack offered without history");
                    }
                    if action == ErrorAction::ContinueOverHttp {
                        prop_assert_eq!(page.error, LoadError::HttpsUnavailable);
                        let site = t.url.as_deref().and_then(|u| site_of(u, "https"));
                        prop_assert!(site.is_some(), "fallback for a page that was not upgraded");
                        allowed.push((site.unwrap(), t.private));
                    }
                    prop_assert!(tap(&mut b, t.id, action).is_ok());
                }
                Step::Close { tab } => {
                    let Some(t) = pick(tab) else { continue };
                    b.core.dispatch(Command::CloseTab(t.id)).unwrap();
                }
                Step::Activate { tab } => {
                    let Some(t) = pick(tab) else { continue };
                    b.core.dispatch(Command::ActivateTab(t.id)).unwrap();
                }
                Step::Reopen => {
                    if b.core.snapshot().can_reopen_closed_tab() {
                        b.core.dispatch(Command::ReopenClosedTab).unwrap();
                    }
                }
                Step::MemoryPressure => {
                    b.core.on_memory_pressure().unwrap();
                }
                Step::ClosePrivate => {
                    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
                    allowed.retain(|(_, private)| !private);
                }
                Step::Burn => {
                    b.core.burn().unwrap();
                    allowed.clear();
                }
            }
            // Every plain-HTTP load the engine was asked for was allowed.
            let calls = b.engine.calls();
            for call in &calls[seen_calls..] {
                if let EngineCall::Load(id, url) = call
                    && let Some(site) = site_of(url, "http")
                {
                    let private = b.engine.tab(*id).is_some_and(|t| t.private);
                    prop_assert!(
                        allowed.contains(&(site, private)),
                        "plain HTTP loaded without the user's choice"
                    );
                }
            }
            seen_calls = calls.len();
            for t in b.core.snapshot().tabs() {
                prop_assert_eq!(b.core.error_page(t.id).is_some(), t.load_error.is_some());
                prop_assert!(!(t.loading && t.load_error.is_some()));
            }
            let snap = b.core.snapshot();
            for u in b.core.take_history_updates() {
                prop_assert!(
                    snap.tabs().iter().any(|t| !t.private
                        && t.load_error.is_none()
                        && t.url.as_deref() == Some(u.url.as_str())),
                    "history from a failed or private page"
                );
            }
        }
    }
}
