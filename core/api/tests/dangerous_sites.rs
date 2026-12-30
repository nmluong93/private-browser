//! Warnings about known phishing and malware sites (ADR 0032), against fake
//! ports. The test plays the adapter: it asks the guard before every load.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, Error, ErrorAction, ErrorPage, LoadError, SiteGuard, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

/// A list with only `phishing.test` on it, as `tools/lists/dangerous.py`
/// writes it.
const LIST: &[u8] = b"PBSITES1\x8c\x0d\xa6\x07\x6b\x80\x2d\x89";
const MAIL: &str = "https://mail.example/inbox";
const PHISHING: &str = "https://login.phishing.test/account?user=me";

fn browser() -> (Browser, SiteGuard) {
    let kind = EngineKind::PerRequest;
    let b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let guard = b.core.site_guard();
    guard.load(LIST).unwrap();
    (b, guard)
}

fn open(b: &mut Browser, url: &str, private: bool) -> TabId {
    let command = Command::OpenTab {
        url: Some(url.into()),
        private,
    };
    b.core.dispatch(command).unwrap().active().unwrap()
}

/// What an adapter reports for a page the guard refuses.
fn refuse(b: &mut Browser, tab: TabId, url: &str) {
    b.core.handle_engine_event(EngineEvent::LoadingUrl {
        tab,
        url: url.into(),
    });
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab,
        error: LoadError::DangerousSite,
    });
}

/// A tab with the mail site on screen and the warning over it.
fn warned_from_mail(b: &mut Browser) -> TabId {
    let tab = open(b, MAIL, false);
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab,
        url: MAIL.into(),
    });
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    b.core.take_history_updates();
    refuse(b, tab, PHISHING);
    tab
}

fn url_of(b: &Browser, tab: TabId) -> Option<String> {
    b.core.snapshot().tab(tab).and_then(|t| t.url.clone())
}

fn last_call(b: &Browser) -> Option<EngineCall> {
    b.engine.calls().last().cloned()
}

#[test]
fn listed_sites_are_refused_in_every_spelling() {
    let (_b, guard) = browser();
    for url in [
        "https://phishing.test/",
        "http://PHISHING.test:8080/x",
        "https://www.phishing.test/",
        "https://phishing.test./",
        "https://safe.example@phishing.test/",
        PHISHING,
    ] {
        assert!(guard.refuses(url, false), "{url}");
        assert!(guard.refuses(url, true), "{url}");
    }
    for url in [
        "https://phishing.test.example/",
        "https://phishing.test@safe.example/",
        "https://safe.example/?u=https://phishing.test/",
        "about:blank",
        "not a url",
    ] {
        assert!(!guard.refuses(url, false), "{url}");
    }
}

#[test]
fn a_damaged_list_leaves_the_one_in_use() {
    let (_b, guard) = browser();
    assert!(guard.load(b"PBSITES1oops").is_err());
    assert!(guard.refuses(PHISHING, false));
}

#[test]
fn the_warning_stands_under_the_dangerous_address_and_is_no_visit() {
    let (mut b, _) = browser();
    let tab = warned_from_mail(&mut b);
    assert_eq!(url_of(&b, tab).as_deref(), Some(PHISHING));
    assert!(b.core.take_history_updates().is_empty());
}

#[test]
fn leaving_the_warning_shows_the_page_the_user_came_from() {
    let (mut b, _) = browser();
    let tab = warned_from_mail(&mut b);
    // Also with older pages: "back" would skip the mail page.
    b.core.handle_engine_event(EngineEvent::HistoryChanged {
        tab,
        can_go_back: true,
        can_go_forward: false,
    });
    assert_eq!(
        b.core.error_page(tab),
        Some(ErrorPage {
            error: LoadError::DangerousSite,
            primary: ErrorAction::ReturnToPage,
            secondary: Some(ErrorAction::OpenDangerousSite),
        })
    );
    // The toolbar's Back does the same as the warning's button.
    for leave in [Command::Stop(tab), Command::GoBack(tab)] {
        refuse(&mut b, tab, PHISHING);
        b.core.dispatch(leave).unwrap();
        assert_eq!(b.core.error_page(tab), None);
        assert_eq!(url_of(&b, tab).as_deref(), Some(MAIL));
        assert_eq!(last_call(&b), Some(EngineCall::Stop(tab)));
    }
}

#[test]
fn a_warning_in_a_new_tab_offers_to_close_it() {
    let (mut b, _) = browser();
    let tab = open(&mut b, PHISHING, false);
    refuse(&mut b, tab, PHISHING);
    let page = b.core.error_page(tab).unwrap();
    assert_eq!(page.primary, ErrorAction::CloseTab);
}

#[test]
fn opening_anyway_covers_that_host_in_that_kind_of_tab() {
    let (mut b, guard) = browser();
    let tab = warned_from_mail(&mut b);
    b.core.open_dangerous_site(tab).unwrap();
    assert_eq!(last_call(&b), Some(EngineCall::Load(tab, PHISHING.into())));
    assert!(!guard.refuses(PHISHING, false));
    assert!(guard.refuses(PHISHING, true), "private tabs still warn");
    assert!(guard.refuses("https://pay.phishing.test/", false));
}

#[test]
fn opening_anyway_needs_a_warning_on_screen() {
    let (mut b, guard) = browser();
    let tab = open(&mut b, PHISHING, false);
    assert_eq!(b.core.open_dangerous_site(tab), Err(Error::NoSiteWarning));
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab,
        error: LoadError::TimedOut,
    });
    assert_eq!(b.core.open_dangerous_site(tab), Err(Error::NoSiteWarning));
    assert!(guard.refuses(PHISHING, false));
}

#[test]
fn a_load_the_engine_refuses_leaves_the_warning_on() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_loads(caps(kind)));
    let guard = b.core.site_guard();
    guard.load(LIST).unwrap();
    let command = Command::OpenTab {
        url: None,
        private: false,
    };
    let tab = b.core.dispatch(command).unwrap().active().unwrap();
    refuse(&mut b, tab, PHISHING);
    assert!(b.core.open_dangerous_site(tab).is_err());
    assert!(guard.refuses(PHISHING, false));
}

#[test]
fn burn_forgets_what_was_opened_anyway_and_keeps_the_list() {
    let (mut b, guard) = browser();
    let tab = warned_from_mail(&mut b);
    b.core.open_dangerous_site(tab).unwrap();
    b.core.dispatch(Command::Burn).unwrap();
    assert!(guard.refuses(PHISHING, false));
}

#[test]
fn forgetting_the_site_forgets_that_it_was_opened_anyway() {
    let (mut b, guard) = browser();
    let tab = warned_from_mail(&mut b);
    b.core.open_dangerous_site(tab).unwrap();
    b.core.forget_site("https://phishing.test/").unwrap();
    assert!(guard.refuses(PHISHING, false));
}

#[test]
fn the_end_of_the_private_session_forgets_its_choices() {
    let (mut b, guard) = browser();
    let tab = open(&mut b, PHISHING, true);
    refuse(&mut b, tab, PHISHING);
    b.core.open_dangerous_site(tab).unwrap();
    assert!(!guard.refuses(PHISHING, true));
    b.core.dispatch(Command::CloseTab(tab)).unwrap();
    assert!(guard.refuses(PHISHING, true));
}
