//! Failed page loads, the error page and the HTTPS-only fallback
//! (ADR 0013), against fake ports.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, EngineEvent, Error, ErrorAction, ErrorPage, LoadError, MAX_HTTP_SITES, PrivacyPolicy,
    TabId,
};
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

fn navigate(b: &mut Browser, tab: TabId, url: &str) {
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: url.into(),
        })
        .unwrap();
}

fn fail(b: &mut Browser, tab: TabId, error: LoadError) {
    b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
    b.core
        .handle_engine_event(EngineEvent::LoadFailed { tab, error });
}

fn last_load(b: &Browser) -> Option<String> {
    b.engine.calls().into_iter().rev().find_map(|c| match c {
        EngineCall::Load(_, url) => Some(url),
        _ => None,
    })
}

fn url_of(b: &Browser, tab: TabId) -> Option<String> {
    b.core.snapshot().tab(tab).and_then(|t| t.url.clone())
}

#[test]
fn an_upgraded_page_without_https_offers_plain_http_as_the_secondary_choice() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/page", false);
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/page"));
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t),
        Some(ErrorPage {
            error: LoadError::HttpsUnavailable,
            primary: ErrorAction::CloseTab,
            secondary: Some(ErrorAction::ContinueOverHttp),
        })
    );
}

#[test]
fn every_secure_connection_failure_of_an_upgraded_page_falls_back() {
    for error in [
        LoadError::ConnectionFailed,
        LoadError::TimedOut,
        LoadError::InsecureConnection,
        LoadError::Other,
    ] {
        let mut b = browser();
        let t = open(&mut b, "http://old.example/", false);
        fail(&mut b, t, error);
        assert_eq!(
            b.core.error_page(t).unwrap().error,
            LoadError::HttpsUnavailable,
            "{error:?}"
        );
    }
}

#[test]
fn failures_plain_http_would_share_are_not_blamed_on_https() {
    for error in [LoadError::Offline, LoadError::HostNotFound] {
        let mut b = browser();
        let t = open(&mut b, "http://old.example/", false);
        fail(&mut b, t, error);
        let page = b.core.error_page(t).unwrap();
        assert_eq!(page.error, error);
        assert_eq!(page.primary, ErrorAction::Retry);
        assert_eq!(page.secondary, None);
    }
}

#[test]
fn a_page_typed_as_https_never_offers_plain_http() {
    let mut b = browser();
    let t = open(&mut b, "https://secure.example/", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    let page = b.core.error_page(t).unwrap();
    assert_eq!(page.error, LoadError::ConnectionFailed);
    assert_ne!(page.secondary, Some(ErrorAction::ContinueOverHttp));
    assert_eq!(b.core.continue_over_http(t), Err(Error::NoHttpFallback));
}

#[test]
fn a_redirect_answered_over_https_so_a_later_failure_is_not_a_fallback() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://new.example/".into(),
    });
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab: t,
        error: LoadError::ConnectionFailed,
    });
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::ConnectionFailed
    );
}

#[test]
fn once_the_upgraded_page_loads_later_failures_are_ordinary() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    b.core.handle_engine_event(EngineEvent::LoadFinished(t));
    fail(&mut b, t, LoadError::TimedOut);
    assert_eq!(b.core.error_page(t).unwrap().error, LoadError::TimedOut);
}

#[test]
fn going_back_forgets_the_upgrade() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    navigate(&mut b, t, "http://old.example/");
    b.core.handle_engine_event(EngineEvent::HistoryChanged {
        tab: t,
        can_go_back: true,
        can_go_forward: false,
    });
    b.core.dispatch(Command::GoBack(t)).unwrap();
    // The engine went back but reports the same URL before failing.
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::ConnectionFailed
    );
}

#[test]
fn continuing_over_http_loads_the_page_and_the_site_for_the_session() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/a?utm_source=x", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.continue_over_http(t).unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/a"));
    assert_eq!(url_of(&b, t).as_deref(), Some("http://old.example/a"));
    assert_eq!(b.core.error_page(t), None, "the new load clears the error");

    // Other pages of the same site load over HTTP too, www included...
    navigate(&mut b, t, "http://www.old.example/b");
    assert_eq!(last_load(&b).as_deref(), Some("http://www.old.example/b"));
    // ...but other sites are still upgraded.
    navigate(&mut b, t, "http://other.example/");
    assert_eq!(last_load(&b).as_deref(), Some("https://other.example/"));
}

#[test]
fn private_tabs_and_normal_tabs_do_not_share_http_choices() {
    let mut b = browser();
    let p = open(&mut b, "http://old.example/", true);
    fail(&mut b, p, LoadError::ConnectionFailed);
    b.core.continue_over_http(p).unwrap();

    let n = open(&mut b, "http://old.example/", false);
    assert_eq!(url_of(&b, n).as_deref(), Some("https://old.example/"));

    // A second private tab shares the private session's choice...
    let p2 = open(&mut b, "http://old.example/", true);
    assert_eq!(url_of(&b, p2).as_deref(), Some("http://old.example/"));
    // ...until the private session ends.
    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let p3 = open(&mut b, "http://old.example/", true);
    assert_eq!(url_of(&b, p3).as_deref(), Some("https://old.example/"));
}

#[test]
fn burn_forgets_every_http_choice() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.continue_over_http(t).unwrap();
    b.core.burn().unwrap();
    let t = open(&mut b, "http://old.example/", false);
    assert_eq!(url_of(&b, t).as_deref(), Some("https://old.example/"));
}

#[test]
fn the_oldest_http_choice_is_forgotten_past_the_limit() {
    let mut b = browser();
    let t = open(&mut b, "https://start.example/", false);
    for i in 0..=MAX_HTTP_SITES {
        navigate(&mut b, t, &format!("http://s{i}.example/"));
        fail(&mut b, t, LoadError::ConnectionFailed);
        b.core.continue_over_http(t).unwrap();
    }
    navigate(&mut b, t, "http://s0.example/");
    assert_eq!(last_load(&b).as_deref(), Some("https://s0.example/"));
    navigate(&mut b, t, &format!("http://s{MAX_HTTP_SITES}.example/"));
    assert_eq!(
        last_load(&b),
        Some(format!("http://s{MAX_HTTP_SITES}.example/"))
    );
}

#[test]
fn an_engine_may_report_missing_https_itself() {
    let mut b = browser();
    let t = open(&mut b, "https://old.example/", false);
    fail(&mut b, t, LoadError::HttpsUnavailable);
    b.core.continue_over_http(t).unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/"));
}

#[test]
fn continuing_a_closed_tab_fails() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.dispatch(Command::CloseTab(t)).unwrap();
    assert!(b.core.continue_over_http(t).is_err());
}

#[test]
fn a_broken_secure_connection_can_only_be_left_or_retried() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    navigate(&mut b, t, "https://bad-cert.example/");
    b.core.handle_engine_event(EngineEvent::HistoryChanged {
        tab: t,
        can_go_back: true,
        can_go_forward: false,
    });
    fail(&mut b, t, LoadError::InsecureConnection);
    assert_eq!(
        b.core.error_page(t),
        Some(ErrorPage {
            error: LoadError::InsecureConnection,
            primary: ErrorAction::GoBack,
            secondary: Some(ErrorAction::Retry),
        })
    );
    assert_eq!(b.core.continue_over_http(t), Err(Error::NoHttpFallback));
}

#[test]
fn ordinary_failures_offer_retry_first_and_back_when_possible() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    fail(&mut b, t, LoadError::Offline);
    assert_eq!(
        b.core.error_page(t),
        Some(ErrorPage {
            error: LoadError::Offline,
            primary: ErrorAction::Retry,
            secondary: None,
        })
    );
    b.core.handle_engine_event(EngineEvent::HistoryChanged {
        tab: t,
        can_go_back: true,
        can_go_forward: false,
    });
    assert_eq!(
        b.core.error_page(t).unwrap().secondary,
        Some(ErrorAction::GoBack)
    );
    // Retry clears the error at once, before the engine reports anything.
    b.core.dispatch(Command::Reload(t)).unwrap();
    assert_eq!(b.core.error_page(t), None);
}

#[test]
fn failed_pages_are_not_saved_to_history() {
    let mut b = browser();
    let t = open(&mut b, "https://down.example/", false);
    b.core.take_history_updates();
    fail(&mut b, t, LoadError::HostNotFound);
    b.core.handle_engine_event(EngineEvent::TitleChanged {
        tab: t,
        title: "Server not found".into(),
    });
    b.core.handle_engine_event(EngineEvent::LoadFinished(t));
    assert!(b.core.take_history_updates().is_empty());
}

#[test]
fn with_https_only_off_plain_http_loads_as_typed() {
    let mut b = browser();
    let policy = PrivacyPolicy {
        https_only: false,
        ..PrivacyPolicy::default()
    };
    b.core.set_policy(policy).unwrap();
    let t = open(&mut b, "http://old.example/", false);
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/"));
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::ConnectionFailed
    );
}

fn allow_http(b: &mut Browser, url: &str, private: bool) -> TabId {
    let t = open(b, url, private);
    fail(b, t, LoadError::ConnectionFailed);
    b.core.continue_over_http(t).unwrap();
    t
}

#[test]
fn regression_a_typed_http_address_offers_the_fallback() {
    let mut b = browser();
    let snap = b
        .core
        .submit_address_bar("  http://old.example/a  ", None, false)
        .unwrap();
    let t = snap.active().unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/a"));
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::HttpsUnavailable
    );
}

#[test]
fn regression_a_typed_http_address_of_an_allowed_site_stays_on_http() {
    let mut b = browser();
    let t = allow_http(&mut b, "http://old.example/", false);
    b.core
        .submit_address_bar("http://old.example/b", Some(t), false)
        .unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/b"));
    // Not in a private tab, whose choices are its own.
    b.core
        .submit_address_bar("http://old.example/b", None, true)
        .unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/b"));
}

#[test]
fn regression_reopening_a_tab_never_loads_plain_http_unasked() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    // The page redirected to plain HTTP (the engine reports it).
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "http://other.example/".into(),
    });
    b.core.dispatch(Command::CloseTab(t)).unwrap();
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    let t = snap.active().unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://other.example/"));
    assert_eq!(url_of(&b, t).as_deref(), Some("https://other.example/"));
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::HttpsUnavailable
    );
}

#[test]
fn regression_waking_a_discarded_tab_never_loads_plain_http_unasked() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "http://other.example/".into(),
    });
    open(&mut b, "https://b.example/", false);
    b.core.dispatch(Command::DiscardTab(t)).unwrap();
    b.core.dispatch(Command::ActivateTab(t)).unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://other.example/"));
}

#[test]
fn regression_a_restored_http_tab_is_upgraded_and_can_fall_back() {
    let mut first = browser();
    allow_http(&mut first, "http://old.example/", false);
    let saved = first.core.export_session();

    let mut b = browser();
    let snap = b.core.restore_session(&saved).unwrap();
    let t = snap.active().unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/"));
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.continue_over_http(t).unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/"));
}

#[test]
fn regression_continue_never_downgrades_a_page_other_than_the_failed_one() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    // The engine shows another page (from its cache) afterwards.
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://bank.example/".into(),
    });
    assert_eq!(b.core.error_page(t), None);
    assert_eq!(b.core.continue_over_http(t), Err(Error::NoHttpFallback));
}

#[test]
fn regression_going_back_from_an_error_page_clears_it() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    navigate(&mut b, t, "http://old.example/");
    b.core.handle_engine_event(EngineEvent::HistoryChanged {
        tab: t,
        can_go_back: true,
        can_go_forward: false,
    });
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.dispatch(Command::GoBack(t)).unwrap();
    assert_eq!(b.core.error_page(t), None);
    assert_eq!(b.core.continue_over_http(t), Err(Error::NoHttpFallback));
}

#[test]
fn regression_retry_after_an_engine_also_finishes_a_failed_load_still_falls_back() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    fail(&mut b, t, LoadError::ConnectionFailed);
    b.core.handle_engine_event(EngineEvent::LoadFinished(t));
    b.core.dispatch(Command::Reload(t)).unwrap();
    fail(&mut b, t, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(t).unwrap().error,
        LoadError::HttpsUnavailable
    );
}

#[test]
fn regression_an_exit_burn_the_engine_refuses_still_forgets_http_choices() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_clears(caps(kind)));
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    allow_http(&mut b, "http://old.example/", false);
    b.core.on_exit();
    let t = open(&mut b, "http://old.example/", false);
    assert_eq!(url_of(&b, t).as_deref(), Some("https://old.example/"));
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
