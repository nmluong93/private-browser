//! Arranging tabs end to end: batch closes reach the engine best effort,
//! end the private session, and pins survive a restart.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, TabId};
use pb_ports::fakes::{FakeEngine, FakePlatform};
use support::{ALL_KINDS, Browser, EngineKind, caps};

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

#[test]
fn closing_other_tabs_closes_them_in_every_engine_and_one_undo_brings_them_back() {
    for kind in ALL_KINDS {
        let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
        let a = open(&mut b, "https://a.example/", false);
        open(&mut b, "https://b.example/", false);
        open(&mut b, "https://c.example/", false);
        b.core.dispatch(Command::CloseOtherTabs(a)).unwrap();
        assert_eq!(b.engine.open_tabs(), [a], "{kind:?}");
        let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
        let urls: Vec<_> = snap.tabs().iter().map(|t| t.url.clone().unwrap()).collect();
        assert_eq!(
            urls,
            [
                "https://a.example/",
                "https://b.example/",
                "https://c.example/"
            ],
            "{kind:?}"
        );
        // Only the tab that had focus is loaded again.
        assert_eq!(b.engine.open_tabs().len(), 2, "{kind:?}");
    }
}

#[test]
fn closing_tabs_to_the_right_removes_them_even_if_the_engine_fails() {
    let kind = EngineKind::Gecko;
    let mut b = Browser::new(kind, FakeEngine::with_failing_closes(caps(kind)));
    let a = open(&mut b, "https://a.example/", false);
    open(&mut b, "https://b.example/", true);
    let snap = b.core.dispatch(Command::CloseTabsToRight(a)).unwrap();
    assert_eq!(snap.tabs().len(), 1);
    assert_eq!(snap.active(), Some(a));
}

#[test]
fn closing_the_last_private_tabs_as_others_starts_a_new_private_identity() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    b.core.start_fingerprinting(&FakePlatform::new(1)).unwrap();
    let normal = open(&mut b, "https://n.example/", false);
    let p = open(&mut b, "https://a.example/", true);
    let before = b
        .core
        .fingerprint_plan(p, "https://a.example/")
        .unwrap()
        .unwrap();
    b.core.dispatch(Command::CloseOtherTabs(normal)).unwrap();
    let p = open(&mut b, "https://a.example/", true);
    let after = b
        .core
        .fingerprint_plan(p, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_ne!(before.seed, after.seed);
}

#[test]
fn pinned_tabs_survive_a_restart_first_and_pinned() {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    open(&mut b, "https://a.example/", false);
    let pinned = open(&mut b, "https://b.example/", false);
    b.core
        .dispatch(Command::SetTabPinned {
            tab: pinned,
            pinned: true,
        })
        .unwrap();
    let saved = b.core.export_session();
    let text = String::from_utf8(saved.clone()).unwrap();
    assert_eq!(text.matches("pinned").count(), 1, "{text}");
    let mut fresh = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let snap = fresh.core.restore_session(&saved).unwrap();
    assert!(snap.tabs()[0].pinned);
    assert_eq!(snap.tabs()[0].url.as_deref(), Some("https://b.example/"));
    assert!(!snap.tabs()[1].pinned);
}

#[test]
fn a_batch_undo_whose_load_fails_changes_nothing_and_can_be_retried() {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let a = open(&mut b, "https://a.example/", false);
    open(&mut b, "https://b.example/", false);
    open(&mut b, "https://c.example/", false);
    b.core.dispatch(Command::CloseOtherTabs(a)).unwrap();
    b.engine.set_failing_loads(true);
    let before = b.core.snapshot();
    let open_before = b.engine.open_tabs();
    assert!(b.core.dispatch(Command::ReopenClosedTab).is_err());
    assert_eq!(b.core.snapshot(), before);
    assert_eq!(
        b.engine.open_tabs(),
        open_before,
        "the opened view is closed again"
    );
    b.engine.set_failing_loads(false);
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    assert_eq!(snap.tabs().len(), 3);
}

#[test]
fn closing_others_fails_cleanly_when_the_kept_tab_cannot_load() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let a = open(&mut b, "https://a.example/", false);
    open(&mut b, "https://b.example/", false);
    b.core.dispatch(Command::DiscardTab(a)).unwrap();
    b.engine.set_failing_loads(true);
    let before = b.core.snapshot();
    assert!(b.core.dispatch(Command::CloseOtherTabs(a)).is_err());
    assert_eq!(b.core.snapshot(), before);
}
