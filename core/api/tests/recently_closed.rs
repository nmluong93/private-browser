//! The "recently closed" list through the core and a simulated engine.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, TabId};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::Gecko;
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

fn closed(b: &Browser) -> Vec<String> {
    b.core
        .snapshot()
        .recently_closed(usize::MAX)
        .into_iter()
        .map(|c| c.url)
        .collect()
}

#[test]
fn a_reopened_entry_gets_a_live_engine_view_and_loads() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    open(&mut b, "https://b.example/", false);
    b.core.dispatch(Command::CloseTab(a)).unwrap();
    let snap = b.core.dispatch(Command::ReopenClosedTabAt(0)).unwrap();
    let id = snap.active().unwrap();
    assert_eq!(
        b.engine.tab(id).unwrap().url(),
        Some("https://a.example/"),
        "the engine opened and loaded it"
    );
    assert!(closed(&b).is_empty());
}

#[test]
fn private_tabs_never_reach_the_list() {
    let mut b = browser();
    open(&mut b, "https://keep.example/", false);
    let p = open(&mut b, "https://private.example/", true);
    b.core.dispatch(Command::CloseTab(p)).unwrap();
    assert!(closed(&b).is_empty());
}

#[test]
fn forget_this_site_and_burn_empty_the_list() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    let c = open(&mut b, "https://c.example/", false);
    open(&mut b, "https://keep.example/", false);
    b.core.dispatch(Command::CloseTab(a)).unwrap();
    b.core.dispatch(Command::CloseTab(c)).unwrap();
    b.core.forget_site("https://a.example/").unwrap();
    assert_eq!(closed(&b), ["https://c.example/"]);
    b.core.burn().unwrap();
    assert!(closed(&b).is_empty());
}

#[test]
fn clearing_the_list_ends_undo_through_the_core() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    open(&mut b, "https://b.example/", false);
    b.core.dispatch(Command::CloseTab(a)).unwrap();
    let snap = b.core.dispatch(Command::ClearClosedTabs).unwrap();
    assert!(!snap.can_reopen_closed_tab());
    assert!(closed(&b).is_empty());
    assert!(b.core.dispatch(Command::ReopenClosedTab).is_err());
}
