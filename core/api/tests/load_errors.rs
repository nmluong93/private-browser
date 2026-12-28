//! Failed page loads, the error page and the HTTPS-only fallback
//! (ADR 0013), against fake ports.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, EngineEvent, Error, ErrorAction, ErrorPage, LoadError, MAX_HTTP_SITES, PrivacyPolicy,
    TabId,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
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

#[test]
fn regression_a_duplicate_of_a_restored_http_tab_can_fall_back() {
    let saved = br#"{"version":1,"active":1,"tabs":[
        {"url":"http://old.example/"},{"url":"https://new.example/"}]}"#;
    let mut b = browser();
    let snap = b.core.restore_session(saved).unwrap();
    // The background placeholder still holds its saved `http` address.
    let original = snap.tabs()[0].id;
    let copy = b
        .core
        .dispatch(Command::DuplicateTab(original))
        .unwrap()
        .active()
        .unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/"));
    fail(&mut b, copy, LoadError::ConnectionFailed);
    assert_eq!(
        b.core.error_page(copy).unwrap().error,
        LoadError::HttpsUnavailable
    );
}
