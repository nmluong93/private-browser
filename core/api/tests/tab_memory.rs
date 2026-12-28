//! The live-tab budget (ADR 0021): only the most recently used normal tabs
//! keep an engine view; older background tabs sleep and reload when used.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, DEFAULT_LIVE_TABS, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{ALL_KINDS, Browser, EngineKind, caps};

fn browser(kind: EngineKind) -> Browser {
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

fn open(b: &mut Browser, n: usize, private: bool) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(format!("https://{n}.example/")),
            private,
        })
        .unwrap()
        .active()
        .unwrap()
}

fn live(b: &Browser) -> Vec<TabId> {
    let snap = b.core.snapshot();
    snap.tabs()
        .iter()
        .filter(|t| !t.discarded)
        .map(|t| t.id)
        .collect()
}

#[test]
fn the_default_budget_is_on() {
    let b = browser(EngineKind::PerRequest);
    assert_eq!(b.core.live_tab_limit(), DEFAULT_LIVE_TABS);
}

#[test]
fn opening_past_the_budget_puts_the_least_recently_used_tab_to_sleep() {
    for kind in ALL_KINDS {
        let mut b = browser(kind);
        b.core.set_live_tab_limit(3);
        let t: Vec<TabId> = (0..3).map(|n| open(&mut b, n, false)).collect();
        // Using the first tab again makes the second the oldest.
        b.core.dispatch(Command::ActivateTab(t[0])).unwrap();
        let d = open(&mut b, 3, false);
        assert_eq!(live(&b), [t[0], t[2], d], "{kind:?}");
        assert_eq!(b.engine.open_tabs(), [t[0], t[2], d], "{kind:?}");
        assert!(b.engine.calls().contains(&EngineCall::Close(t[1])));
        // The sleeping tab keeps its address and reloads when used, and
        // the next oldest goes to sleep.
        let snap = b.core.dispatch(Command::ActivateTab(t[1])).unwrap();
        assert_eq!(
            snap.tab(t[1]).unwrap().url.as_deref(),
            Some("https://1.example/")
        );
        assert_eq!(live(&b), [t[0], t[1], d], "{kind:?}");
        assert_eq!(
            b.engine.tab(t[1]).unwrap().url(),
            Some("https://1.example/")
        );
    }
}

#[test]
fn switching_between_live_tabs_never_discards() {
    let mut b = browser(EngineKind::WebKit);
    b.core.set_live_tab_limit(2);
    let a = open(&mut b, 0, false);
    let c = open(&mut b, 1, false);
    let before = b.engine.calls().len();
    for _ in 0..5 {
        b.core.dispatch(Command::ActivateTab(a)).unwrap();
        b.core.dispatch(Command::ActivateTab(c)).unwrap();
    }
    assert_eq!(b.engine.calls().len(), before);
}

#[test]
fn private_tabs_are_never_counted_or_put_to_sleep() {
    let mut b = browser(EngineKind::PerRequest);
    b.core.set_live_tab_limit(1);
    let p1 = open(&mut b, 0, true);
    let p2 = open(&mut b, 1, true);
    let n = open(&mut b, 2, false);
    assert_eq!(live(&b), [p1, p2, n]);
    open(&mut b, 3, false);
    assert!(!live(&b).contains(&n));
    assert!(live(&b).contains(&p1) && live(&b).contains(&p2));
}

#[test]
fn lowering_the_budget_applies_now_and_zero_turns_it_off() {
    let mut b = browser(EngineKind::Gecko);
    b.core.set_live_tab_limit(0);
    let t: Vec<TabId> = (0..12).map(|n| open(&mut b, n, false)).collect();
    assert_eq!(live(&b).len(), 12);
    assert_eq!(b.core.set_live_tab_limit(4), 8);
    assert_eq!(live(&b), t[8..]);
    assert_eq!(b.core.set_live_tab_limit(4), 0);
}

#[test]
fn a_tab_the_engine_fails_to_close_still_sleeps_and_the_command_succeeds() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_closes(caps(kind)));
    b.core.set_live_tab_limit(1);
    let a = open(&mut b, 0, false);
    let c = open(&mut b, 1, false);
    assert_eq!(live(&b), [c]);
    assert!(b.core.snapshot().tab(a).unwrap().discarded);
}

#[test]
fn recent_tabs_lists_open_tabs_most_recently_used_first() {
    let mut b = browser(EngineKind::PerRequest);
    let t: Vec<TabId> = (0..4).map(|n| open(&mut b, n, false)).collect();
    b.core.dispatch(Command::ActivateTab(t[1])).unwrap();
    assert_eq!(b.core.recent_tabs(10), [t[1], t[3], t[2], t[0]]);
    assert_eq!(b.core.recent_tabs(2), [t[1], t[3]]);
    // Closing the active tab focuses its neighbour, which becomes recent.
    b.core.dispatch(Command::CloseTab(t[1])).unwrap();
    assert_eq!(b.core.recent_tabs(10), [t[2], t[3], t[0]]);
    b.core.dispatch(Command::Burn).unwrap();
    assert!(b.core.recent_tabs(10).is_empty());
}

#[test]
fn a_reopened_tab_counts_as_used() {
    let mut b = browser(EngineKind::PerRequest);
    b.core.set_live_tab_limit(2);
    let a = open(&mut b, 0, false);
    let c = open(&mut b, 1, false);
    b.core.dispatch(Command::CloseTab(c)).unwrap();
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    let reopened = snap.active().unwrap();
    assert_eq!(live(&b), [a, reopened]);
    assert_eq!(b.core.recent_tabs(1), [reopened]);
}
