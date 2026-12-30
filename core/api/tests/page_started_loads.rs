//! Loads a page starts itself: the old page, still on screen and running,
//! gets neither the next site's address nor its permissions, history
//! entry or plain-HTTP choice.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, EngineEvent, Error, LoadError, Permission, PermissionAnswer, PermissionPrompt, TabId,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

const EVIL: &str = "https://evil.example/";
const MEET: &str = "https://meet.example/";

fn browser() -> Browser {
    let kind = EngineKind::PerRequest;
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

/// A tab with `url` loaded and on screen.
fn on_screen(b: &mut Browser, url: &str) -> TabId {
    let snap = b
        .core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap();
    let tab = snap.active().unwrap();
    shows(b, tab, url);
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    tab
}

fn shows(b: &mut Browser, tab: TabId, url: &str) {
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab,
        url: url.into(),
    });
}

fn loading(b: &mut Browser, tab: TabId, url: &str) {
    b.core.handle_engine_event(EngineEvent::LoadingUrl {
        tab,
        url: url.into(),
    });
}

fn fail(b: &mut Browser, tab: TabId) {
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab,
        error: LoadError::ConnectionFailed,
    });
}

fn from_page(tab: TabId, url: &str) -> Command {
    Command::NavigateFromPage {
        tab,
        url: url.into(),
    }
}

fn url_of(b: &Browser, tab: TabId) -> Option<String> {
    b.core.snapshot().tab(tab).unwrap().url.clone()
}

fn last_load(b: &Browser) -> Option<String> {
    b.engine.calls().into_iter().rev().find_map(|c| match c {
        EngineCall::Load(_, url) => Some(url),
        _ => None,
    })
}

/// A tab on another page, with the camera always allowed on [`MEET`].
fn meet_allowed() -> (Browser, TabId) {
    let mut b = browser();
    let meet = on_screen(&mut b, MEET);
    b.core
        .answer_permission(
            meet,
            Permission::Camera,
            MEET,
            "meet.example",
            PermissionAnswer::AllowAlways,
        )
        .unwrap();
    let evil = on_screen(&mut b, EVIL);
    (b, evil)
}

#[test]
fn regression_a_page_leaving_for_a_site_never_gets_its_camera() {
    let (mut b, tab) = meet_allowed();
    // Nothing answers on that port, so the old page keeps running.
    b.core
        .dispatch(from_page(tab, "http://meet.example:81/"))
        .unwrap();
    assert_eq!(url_of(&b, tab).as_deref(), Some(EVIL));
    for page in [EVIL, MEET, "https://meet.example:81/"] {
        assert_ne!(
            b.core.permission_prompt(tab, Permission::Camera, page),
            Ok(PermissionPrompt::Allow)
        );
    }
}

#[test]
fn regression_the_old_page_never_gets_the_camera_of_the_site_the_user_typed() {
    let (mut b, tab) = meet_allowed();
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: MEET.into(),
        })
        .unwrap();
    // Also when the shell wrongly passes the tab's address.
    for page in [EVIL, MEET] {
        assert_eq!(
            b.core.permission_prompt(tab, Permission::Camera, page),
            Ok(PermissionPrompt::Block)
        );
        assert_eq!(
            b.core.answer_permission(
                tab,
                Permission::Camera,
                page,
                "meet.example",
                PermissionAnswer::AllowOnce,
            ),
            Err(Error::PermissionSiteChanged)
        );
    }
    shows(&mut b, tab, MEET);
    assert_eq!(
        b.core.permission_prompt(tab, Permission::Camera, MEET),
        Ok(PermissionPrompt::Allow)
    );
}

#[test]
fn a_link_to_plain_http_is_upgraded_and_can_fall_back() {
    let mut b = browser();
    let tab = on_screen(&mut b, EVIL);
    b.core
        .dispatch(from_page(tab, "http://old.example/a"))
        .unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/a"));
    loading(&mut b, tab, "https://old.example/a");
    fail(&mut b, tab);
    assert_eq!(url_of(&b, tab).as_deref(), Some("https://old.example/a"));
    assert_eq!(
        b.core.error_page(tab).unwrap().error,
        LoadError::HttpsUnavailable
    );
    b.core.continue_over_http(tab).unwrap();
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/a"));
    assert_eq!(url_of(&b, tab).as_deref(), Some(EVIL), "until it shows");
}

#[test]
fn a_failure_after_a_redirect_is_not_blamed_on_the_upgrade() {
    let mut b = browser();
    let tab = on_screen(&mut b, EVIL);
    b.core
        .dispatch(from_page(tab, "http://old.example/"))
        .unwrap();
    loading(&mut b, tab, "https://new.example/");
    fail(&mut b, tab);
    assert_eq!(
        b.core.error_page(tab).unwrap().error,
        LoadError::ConnectionFailed
    );
    assert_eq!(b.core.continue_over_http(tab), Err(Error::NoHttpFallback));
}

#[test]
fn a_load_that_never_showed_a_page_is_not_a_visit() {
    let mut b = browser();
    let tab = on_screen(&mut b, EVIL);
    b.core.take_history_updates();
    // Stopped by the page, or a download.
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: MEET.into(),
        })
        .unwrap();
    b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    assert!(b.core.take_history_updates().is_empty());
    assert_eq!(url_of(&b, tab).as_deref(), Some(EVIL));
    // The next page is.
    b.core.dispatch(from_page(tab, MEET)).unwrap();
    shows(&mut b, tab, MEET);
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    let visits = b.core.take_history_updates();
    assert_eq!(visits.len(), 1);
    assert_eq!(visits[0].url, MEET);
}

#[test]
fn a_page_cannot_send_its_tab_to_a_forbidden_address() {
    let mut b = browser();
    let tab = on_screen(&mut b, EVIL);
    let refused = b.core.dispatch(from_page(tab, "javascript:alert(1)"));
    assert!(refused.is_err());
    assert_eq!(url_of(&b, tab).as_deref(), Some(EVIL));
}
