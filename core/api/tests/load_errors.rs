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

#[derive(Debug, Clone)]
enum Step {
    Open {
        site: usize,
        http: bool,
        private: bool,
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
    prop_oneof![
        3 => (0..4usize, any::<bool>(), any::<bool>())
            .prop_map(|(site, http, private)| Step::Open { site, http, private }),
        3 => (tab.clone(), error()).prop_map(|(tab, error)| Step::Fail { tab, error }),
        1 => tab.clone().prop_map(|tab| Step::Finish { tab }),
        3 => (tab, any::<bool>()).prop_map(|(tab, secondary)| Step::Tap { tab, secondary }),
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

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Plain HTTP only ever loads for a site the user chose it for, in
    /// that kind of tab, in the current session; it is never the
    /// highlighted button; and failed pages never reach history.
    #[test]
    fn plain_http_needs_the_users_choice_in_random_sessions(
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let mut b = browser();
        // Model of what the user allowed: (site, private).
        let mut allowed: Vec<(usize, bool)> = Vec::new();
        for s in &steps {
            let snap = b.core.snapshot();
            let pick = |i: usize| snap.tabs().get(i).cloned();
            match *s {
                Step::Open { site, http, private } => {
                    let scheme = if http { "http" } else { "https" };
                    open(&mut b, &format!("{scheme}://site{site}.example/"), private);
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
                    if action == ErrorAction::GoBack && !t.can_go_back {
                        prop_assert!(false, "GoBack offered without history");
                    }
                    if action == ErrorAction::ContinueOverHttp {
                        prop_assert_eq!(page.error, LoadError::HttpsUnavailable);
                        let site = t.url.as_deref().and_then(|u| {
                            u.strip_prefix("https://site")?.chars().next()?.to_digit(10)
                        });
                        allowed.push((site.unwrap() as usize, t.private));
                    }
                    prop_assert!(tap(&mut b, t.id, action).is_ok());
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
            for t in b.core.snapshot().tabs() {
                prop_assert_eq!(b.core.error_page(t.id).is_some(), t.load_error.is_some());
                if let Some(rest) = t.url.as_deref().and_then(|u| u.strip_prefix("http://site")) {
                    let site = rest.chars().next().unwrap().to_digit(10).unwrap() as usize;
                    prop_assert!(
                        allowed.contains(&(site, t.private)),
                        "plain HTTP without the user's choice"
                    );
                }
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
