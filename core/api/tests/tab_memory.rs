//! The live-tab budget (ADR 0021): only the most recently used normal tabs
//! keep an engine view; older background tabs sleep and reload when used.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, DEFAULT_LIVE_TABS, EngineEvent, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{ALL_KINDS, Browser, EngineKind, caps};

fn browser(kind: EngineKind) -> Browser {
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

/// Open a tab and let its page finish loading.
fn open(b: &mut Browser, n: usize, private: bool) -> TabId {
    let tab = b
        .core
        .dispatch(Command::OpenTab {
            url: Some(format!("https://{n}.example/")),
            private,
        })
        .unwrap()
        .active()
        .unwrap();
    finish(b, tab);
    tab
}

fn finish(b: &mut Browser, tab: TabId) {
    b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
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
    assert_eq!(b.core.recent_tabs(None, 10), [t[1], t[3], t[2], t[0]]);
    assert_eq!(b.core.recent_tabs(None, 2), [t[1], t[3]]);
    // Closing the active tab focuses its neighbour, which becomes recent.
    b.core.dispatch(Command::CloseTab(t[1])).unwrap();
    assert_eq!(b.core.recent_tabs(None, 10), [t[2], t[3], t[0]]);
    b.core.dispatch(Command::Burn).unwrap();
    assert!(b.core.recent_tabs(None, 10).is_empty());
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
    assert_eq!(b.core.recent_tabs(None, 1), [reopened]);
}

#[test]
fn regression_loading_a_sleeping_background_tab_keeps_it_awake() {
    for kind in ALL_KINDS {
        for reload in [false, true] {
            let mut b = browser(kind);
            b.core.set_live_tab_limit(2);
            let t: Vec<TabId> = (0..3).map(|n| open(&mut b, n, false)).collect();
            assert!(b.core.snapshot().tab(t[0]).unwrap().discarded);
            let cmd = if reload {
                Command::Reload(t[0])
            } else {
                Command::Navigate {
                    tab: t[0],
                    url: "https://new.example/".into(),
                }
            };
            b.core.dispatch(cmd).unwrap();
            let snap = b.core.snapshot();
            let tab = snap.tab(t[0]).unwrap();
            assert!(!tab.discarded && tab.loading, "{kind:?} reload={reload}");
            assert!(b.engine.open_tabs().contains(&t[0]));
            assert_eq!(snap.active(), Some(t[2]));
            // It counts as used just now: the other background tab sleeps
            // once the load ends.
            finish(&mut b, t[0]);
            assert_eq!(live(&b), [t[0], t[2]], "{kind:?} reload={reload}");
        }
    }
}

#[test]
fn regression_loading_a_restored_tab_that_was_never_active_keeps_it_awake() {
    let mut before = browser(EngineKind::PerRequest);
    for n in 0..3 {
        open(&mut before, n, false);
    }
    let saved = before.core.export_session();
    let mut b = browser(EngineKind::PerRequest);
    b.core.set_live_tab_limit(1);
    let snap = b.core.restore_session(&saved).unwrap();
    let first = snap.tabs()[0].id;
    assert_eq!(live(&b), [snap.active().unwrap()]);
    b.core.dispatch(Command::Reload(first)).unwrap();
    assert!(!b.core.snapshot().tab(first).unwrap().discarded);
}

#[test]
fn a_background_tab_still_loading_is_not_put_to_sleep() {
    let mut b = browser(EngineKind::WebKit);
    b.core.set_live_tab_limit(1);
    let a = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("https://slow.example/".into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    let c = open(&mut b, 1, false);
    assert_eq!(live(&b), [a, c], "the slow page keeps loading");
    assert!(b.core.handle_engine_event(EngineEvent::LoadFinished(a)));
    assert_eq!(live(&b), [c]);
}

#[test]
fn recent_tabs_can_keep_private_and_normal_tabs_apart() {
    let mut b = browser(EngineKind::PerRequest);
    let n1 = open(&mut b, 0, false);
    let p = open(&mut b, 1, true);
    let n2 = open(&mut b, 2, false);
    assert_eq!(b.core.recent_tabs(Some(false), 10), [n2, n1]);
    assert_eq!(b.core.recent_tabs(Some(true), 10), [p]);
    assert_eq!(b.core.recent_tabs(None, 10), [n2, p, n1]);
}

#[test]
fn a_failed_open_at_the_budget_changes_nothing() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    b.core.set_live_tab_limit(2);
    open(&mut b, 0, false);
    open(&mut b, 1, false);
    let before = (live(&b), b.core.recent_tabs(None, 10));
    b.engine.set_failing_loads(true);
    assert!(
        b.core
            .dispatch(Command::OpenTab {
                url: Some("https://2.example/".into()),
                private: false,
            })
            .is_err()
    );
    assert_eq!((live(&b), b.core.recent_tabs(None, 10)), before);
}

#[test]
fn closing_the_active_tab_wakes_its_neighbour_within_the_budget() {
    let mut b = browser(EngineKind::Gecko);
    b.core.set_live_tab_limit(2);
    let t: Vec<TabId> = (0..4).map(|n| open(&mut b, n, false)).collect();
    b.core.dispatch(Command::ActivateTab(t[1])).unwrap();
    finish(&mut b, t[1]);
    assert_eq!(live(&b), [t[1], t[3]]);
    // Closing t[1] focuses t[2], which wakes; t[3] stays as most recent.
    b.core.dispatch(Command::CloseTab(t[1])).unwrap();
    assert_eq!(live(&b), [t[2], t[3]]);
    assert_eq!(b.core.snapshot().active(), Some(t[2]));
}
