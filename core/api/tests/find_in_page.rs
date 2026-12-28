//! Find in page through the core and a simulated engine (ADR 0025).

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, FindRequest, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

fn browser(kind: EngineKind) -> (Browser, TabId) {
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let tab = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("https://a.example/".into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    (b, tab)
}

fn finds(b: &Browser) -> Vec<FindRequest> {
    b.engine
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            EngineCall::Find(_, r) => Some(r),
            _ => None,
        })
        .collect()
}

#[test]
fn a_search_reaches_the_engine_and_its_matches_reach_the_snapshot() {
    for kind in [
        EngineKind::PerRequest,
        EngineKind::WebKit,
        EngineKind::Gecko,
    ] {
        let (mut b, tab) = browser(kind);
        b.core
            .dispatch(Command::FindInPage {
                tab,
                query: "privacy".into(),
            })
            .unwrap();
        assert!(b.core.handle_engine_event(EngineEvent::FindResult {
            tab,
            current: 1,
            total: 3,
        }));
        b.core.dispatch(Command::FindNext(tab)).unwrap();
        b.core.dispatch(Command::FindPrevious(tab)).unwrap();
        let snap = b.core.dispatch(Command::StopFinding(tab)).unwrap();
        assert_eq!(
            finds(&b),
            [
                FindRequest::Start("privacy".into()),
                FindRequest::Next,
                FindRequest::Previous,
                FindRequest::Stop,
            ]
        );
        assert!(snap.tabs()[0].find.is_none());
    }
}

#[test]
fn the_snapshot_shows_the_current_match() {
    let (mut b, tab) = browser(EngineKind::WebKit);
    b.core
        .dispatch(Command::FindInPage {
            tab,
            query: "a".into(),
        })
        .unwrap();
    b.core.handle_engine_event(EngineEvent::FindResult {
        tab,
        current: 2,
        total: 7,
    });
    let snap = b.core.snapshot();
    let find = snap.tabs()[0].find.as_ref().unwrap();
    assert_eq!((find.query.as_str(), find.current, find.total), ("a", 2, 7));
}

#[test]
fn navigating_ends_the_search() {
    let (mut b, tab) = browser(EngineKind::Gecko);
    b.core
        .dispatch(Command::FindInPage {
            tab,
            query: "a".into(),
        })
        .unwrap();
    b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
    assert!(b.core.snapshot().tabs()[0].find.is_none());
    // A late result for the old page does not bring the search back.
    assert!(!b.core.handle_engine_event(EngineEvent::FindResult {
        tab,
        current: 1,
        total: 1,
    }));
    assert!(b.core.snapshot().tabs()[0].find.is_none());
}

#[test]
fn a_search_in_a_private_tab_is_not_saved_in_the_session() {
    let (mut b, _) = browser(EngineKind::WebKit);
    let private = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("https://p.example/".into()),
            private: true,
        })
        .unwrap()
        .active()
        .unwrap();
    b.core
        .dispatch(Command::FindInPage {
            tab: private,
            query: "secret words".into(),
        })
        .unwrap();
    let saved = b.core.export_session();
    assert!(!String::from_utf8_lossy(&saved).contains("secret"));
}

#[test]
fn a_search_is_not_saved_in_the_session() {
    let (mut b, tab) = browser(EngineKind::WebKit);
    b.core
        .dispatch(Command::FindInPage {
            tab,
            query: "secret words".into(),
        })
        .unwrap();
    let saved = b.core.export_session();
    assert!(!String::from_utf8_lossy(&saved).contains("secret"));
}
