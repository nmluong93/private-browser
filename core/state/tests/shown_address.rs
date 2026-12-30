//! Which address a tab shows while a load is in progress: a page still on
//! screen never stands under an address it does not have.
#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, LoadError, TabId};
use pb_state::{BrowserState, Command};

const PAGE: &str = "https://evil.example/";
const BANK: &str = "https://bank.example/";

/// A tab showing [`PAGE`].
fn on_page() -> (BrowserState, TabId) {
    let mut s = BrowserState::default();
    s.apply(Command::OpenTab {
        url: Some(PAGE.into()),
        private: false,
    })
    .unwrap();
    let t = s.active().unwrap();
    send(&mut s, EngineEvent::LoadStarted(t));
    send(&mut s, url_changed(t, PAGE));
    send(&mut s, EngineEvent::LoadFinished(t));
    (s, t)
}

fn send(s: &mut BrowserState, e: EngineEvent) -> bool {
    s.apply_event(e, |u| u.starts_with("http").then(|| u.to_owned()))
}

fn url_changed(tab: TabId, url: &str) -> EngineEvent {
    EngineEvent::UrlChanged {
        tab,
        url: url.into(),
    }
}

fn loading(tab: TabId, url: &str) -> EngineEvent {
    EngineEvent::LoadingUrl {
        tab,
        url: url.into(),
    }
}

fn failed(tab: TabId) -> EngineEvent {
    EngineEvent::LoadFailed {
        tab,
        error: LoadError::TimedOut,
    }
}

fn navigate(tab: TabId, url: &str) -> Command {
    Command::Navigate {
        tab,
        url: url.into(),
    }
}

fn from_page(tab: TabId, url: &str) -> Command {
    Command::NavigateFromPage {
        tab,
        url: url.into(),
    }
}

fn shown(s: &BrowserState, t: TabId) -> Option<&str> {
    s.tab(t).unwrap().url.as_deref()
}

#[test]
fn regression_a_page_cannot_show_another_address_while_its_load_hangs() {
    let (mut s, t) = on_page();
    s.apply(from_page(t, BANK)).unwrap();
    assert_eq!(shown(&s, t), Some(PAGE));
    assert!(s.tab(t).unwrap().loading);
    send(&mut s, EngineEvent::LoadStarted(t));
    assert_eq!(shown(&s, t), Some(PAGE));
    // The bank's page is really on screen now.
    assert!(send(&mut s, url_changed(t, BANK)));
    assert_eq!(shown(&s, t), Some(BANK));
}

#[test]
fn regression_a_load_behind_an_error_page_shows_the_pages_own_address() {
    let (mut s, t) = on_page();
    send(&mut s, loading(t, BANK));
    send(&mut s, failed(t));
    assert_eq!(shown(&s, t), Some(BANK), "the error page names what failed");
    // The page behind the error page starts something else.
    send(&mut s, EngineEvent::LoadStarted(t));
    let tab = s.tab(t).unwrap();
    assert_eq!(tab.load_error, None);
    assert_eq!(tab.url.as_deref(), Some(PAGE));
}

#[test]
fn an_address_the_user_chose_shows_at_once() {
    let (mut s, t) = on_page();
    s.apply(navigate(t, BANK)).unwrap();
    assert_eq!(shown(&s, t), Some(BANK));
    assert_eq!(s.tab(t).unwrap().page_url(), Some(Some(PAGE)));
}

#[test]
fn a_page_cannot_take_over_the_address_the_user_is_loading() {
    let (mut s, t) = on_page();
    s.apply(navigate(t, BANK)).unwrap();
    send(&mut s, loading(t, "https://slow.example/"));
    assert_eq!(shown(&s, t), Some(PAGE));

    // Stopping the user's load leaves the old page on screen too.
    s.apply(navigate(t, BANK)).unwrap();
    send(&mut s, EngineEvent::LoadStarted(t));
    send(&mut s, EngineEvent::LoadFinished(t));
    assert_eq!(shown(&s, t), Some(PAGE));

    s.apply(navigate(t, BANK)).unwrap();
    s.apply(Command::Stop(t)).unwrap();
    assert_eq!(shown(&s, t), Some(PAGE));
}

#[test]
fn regression_a_retry_never_puts_the_old_page_under_the_failed_address() {
    let (mut s, t) = on_page();
    s.apply(navigate(t, BANK)).unwrap();
    send(&mut s, failed(t));
    assert_eq!(shown(&s, t), Some(BANK));
    s.apply(Command::Reload(t)).unwrap();
    assert_eq!(shown(&s, t), Some(PAGE), "the error page is gone");
    assert_eq!(s.tab(t).unwrap().loading_url(), Some(BANK));
    send(&mut s, EngineEvent::LoadStarted(t));
    assert_eq!(shown(&s, t), Some(PAGE));
    send(&mut s, failed(t));
    assert_eq!(shown(&s, t), Some(BANK));

    s.apply(Command::SetDesktopMode {
        tab: t,
        desktop: true,
    })
    .unwrap();
    assert_eq!(shown(&s, t), Some(PAGE));
    send(&mut s, failed(t));

    send(
        &mut s,
        EngineEvent::HistoryChanged {
            tab: t,
            can_go_back: true,
            can_go_forward: false,
        },
    );
    s.apply(Command::GoBack(t)).unwrap();
    assert_eq!(shown(&s, t), Some(PAGE));
}

#[test]
fn reloading_during_a_load_goes_back_to_the_page_on_screen() {
    let (mut s, t) = on_page();
    s.apply(navigate(t, BANK)).unwrap();
    s.apply(Command::Reload(t)).unwrap();
    assert_eq!(shown(&s, t), Some(PAGE));
    assert_eq!(s.tab(t).unwrap().loading_url(), Some(PAGE));
}

#[test]
fn a_failure_after_redirects_names_the_address_that_failed() {
    let (mut s, t) = on_page();
    s.apply(navigate(t, BANK)).unwrap();
    send(&mut s, loading(t, "https://login.example/"));
    send(&mut s, failed(t));
    assert_eq!(shown(&s, t), Some("https://login.example/"));
}

#[test]
fn a_page_whose_address_cannot_be_shown_never_borrows_one() {
    let (mut s, t) = on_page();
    send(&mut s, url_changed(t, "blob:https://evil.example/1"));
    assert_eq!(shown(&s, t), None);
    s.apply(from_page(t, BANK)).unwrap();
    assert_eq!(shown(&s, t), None);
}

#[test]
fn a_new_tab_shows_its_address_before_its_first_page() {
    let mut s = BrowserState::default();
    s.apply(Command::OpenTab {
        url: Some(BANK.into()),
        private: false,
    })
    .unwrap();
    let t = s.active().unwrap();
    send(&mut s, EngineEvent::LoadStarted(t));
    assert_eq!(shown(&s, t), Some(BANK));
    assert_eq!(s.tab(t).unwrap().page_url(), None);
    // Discarding forgets the page the view had shown.
    send(&mut s, url_changed(t, BANK));
    s.apply(Command::OpenTab {
        url: None,
        private: false,
    })
    .unwrap();
    s.apply(Command::DiscardTab(t)).unwrap();
    assert_eq!(s.tab(t).unwrap().page_url(), None);
    assert_eq!(shown(&s, t), Some(BANK));
}

#[test]
fn both_ways_back_from_a_dangerous_site_warning_show_the_page_behind_it() {
    for leave in [Command::Stop, Command::GoBack] {
        let (mut s, t) = on_page();
        send(&mut s, loading(t, BANK));
        send(
            &mut s,
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::DangerousSite,
            },
        );
        assert_eq!(s.tab(t).unwrap().url.as_deref(), Some(BANK));
        assert_eq!(s.apply(leave(t)).unwrap(), [pb_state::Effect::Stop(t)]);
        let tab = s.tab(t).unwrap();
        assert_eq!(tab.url.as_deref(), Some(PAGE));
        assert_eq!(tab.load_error, None);
    }
}
