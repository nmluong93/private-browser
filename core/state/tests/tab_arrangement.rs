//! Arranging tabs: move, pin, duplicate, close others or to the right, and
//! undoing a batch close in one step.

#![allow(clippy::unwrap_used)]

use pb_ports::TabId;
use pb_state::{BrowserState, Command, Effect, Error, MAX_CLOSED_TABS, MAX_TABS, RestoredTab};

fn open(s: &mut BrowserState, url: &str) -> TabId {
    open_with(s, url, false)
}

fn open_with(s: &mut BrowserState, url: &str, private: bool) -> TabId {
    s.apply(Command::OpenTab {
        url: Some(url.into()),
        private,
    })
    .unwrap();
    s.active().unwrap()
}

fn urls(s: &BrowserState) -> Vec<&str> {
    s.tabs()
        .iter()
        .map(|t| t.url.as_deref().unwrap_or(""))
        .collect()
}

fn strip(n: usize) -> (BrowserState, Vec<TabId>) {
    let mut s = BrowserState::default();
    let ids = (0..n)
        .map(|i| open(&mut s, &format!("https://{i}.test/")))
        .collect();
    (s, ids)
}

fn pin(s: &mut BrowserState, tab: TabId) {
    s.apply(Command::SetTabPinned { tab, pinned: true })
        .unwrap();
}

#[test]
fn moving_a_tab_reorders_the_strip_without_engine_work() {
    let (mut s, ids) = strip(4);
    let effects = s.apply(Command::MoveTab { tab: ids[3], to: 0 }).unwrap();
    assert!(effects.is_empty());
    assert_eq!(
        urls(&s),
        [
            "https://3.test/",
            "https://0.test/",
            "https://1.test/",
            "https://2.test/"
        ]
    );
    s.apply(Command::MoveTab {
        tab: ids[3],
        to: 99,
    })
    .unwrap();
    assert_eq!(s.tabs().last().unwrap().id, ids[3], "clamped to the end");
    assert_eq!(s.active(), Some(ids[3]), "focus is unchanged");
}

#[test]
fn pinned_tabs_stay_first_and_moves_stay_in_their_group() {
    let (mut s, ids) = strip(4);
    pin(&mut s, ids[2]);
    pin(&mut s, ids[3]);
    assert_eq!(s.pinned_count(), 2);
    assert_eq!(s.tabs()[0].id, ids[2]);
    assert_eq!(s.tabs()[1].id, ids[3]);
    // An unpinned tab cannot move into the pinned group, nor a pinned one out.
    s.apply(Command::MoveTab { tab: ids[0], to: 0 }).unwrap();
    assert_eq!(s.tabs()[2].id, ids[0]);
    s.apply(Command::MoveTab { tab: ids[2], to: 3 }).unwrap();
    assert_eq!(s.tabs()[1].id, ids[2]);
    // Unpinning puts the tab first among the others.
    s.apply(Command::SetTabPinned {
        tab: ids[2],
        pinned: false,
    })
    .unwrap();
    assert_eq!(s.pinned_count(), 1);
    assert_eq!(s.tabs()[1].id, ids[2]);
    assert!(!s.tabs()[1].pinned);
}

#[test]
fn pinning_twice_changes_nothing() {
    let (mut s, ids) = strip(2);
    pin(&mut s, ids[1]);
    let before = s.clone();
    pin(&mut s, ids[1]);
    assert_eq!(s, before);
}

#[test]
fn duplicating_opens_the_same_page_next_to_it_and_focuses_it() {
    let (mut s, ids) = strip(3);
    let effects = s.apply(Command::DuplicateTab(ids[0])).unwrap();
    let copy = s.active().unwrap();
    assert_ne!(copy, ids[0]);
    assert_eq!(s.tabs()[1].id, copy);
    assert_eq!(s.tabs()[1].url.as_deref(), Some("https://0.test/"));
    assert_eq!(
        effects,
        [
            Effect::OpenTab {
                id: copy,
                private: false
            },
            Effect::LoadUrl(copy, "https://0.test/".into())
        ]
    );
}

#[test]
fn a_duplicate_keeps_the_private_flag_but_not_the_pin() {
    let mut s = BrowserState::default();
    let private = open_with(&mut s, "https://p.test/", true);
    s.apply(Command::DuplicateTab(private)).unwrap();
    assert!(s.active_tab().unwrap().private);
    pin(&mut s, private);
    s.apply(Command::DuplicateTab(private)).unwrap();
    let copy = s.active_tab().unwrap();
    assert!(!copy.pinned);
    assert_eq!(s.pinned_count(), 1);
}

#[test]
fn close_other_tabs_keeps_pinned_tabs_and_focuses_the_kept_one() {
    let (mut s, ids) = strip(5);
    pin(&mut s, ids[0]);
    let effects = s.apply(Command::CloseOtherTabs(ids[2])).unwrap();
    assert_eq!(urls(&s), ["https://0.test/", "https://2.test/"]);
    assert_eq!(s.active(), Some(ids[2]));
    let closed: Vec<TabId> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::CloseTab(t) => Some(*t),
            _ => None,
        })
        .collect();
    assert_eq!(closed, [ids[1], ids[3], ids[4]]);
}

#[test]
fn close_tabs_to_the_right_moves_focus_to_the_tab_when_needed() {
    let (mut s, ids) = strip(4);
    assert_eq!(s.active(), Some(ids[3]));
    s.apply(Command::CloseTabsToRight(ids[1])).unwrap();
    assert_eq!(urls(&s), ["https://0.test/", "https://1.test/"]);
    assert_eq!(s.active(), Some(ids[1]));
    let (mut s, ids) = strip(4);
    s.apply(Command::ActivateTab(ids[0])).unwrap();
    s.apply(Command::CloseTabsToRight(ids[1])).unwrap();
    assert_eq!(s.active(), Some(ids[0]), "focus kept when it survives");
}

#[test]
fn one_reopen_undoes_a_whole_batch_close_in_the_old_order() {
    let (mut s, ids) = strip(5);
    s.apply(Command::CloseTab(ids[4])).unwrap();
    s.apply(Command::CloseOtherTabs(ids[2])).unwrap();
    assert_eq!(s.tabs().len(), 1);
    let effects = s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(
        urls(&s),
        [
            "https://0.test/",
            "https://1.test/",
            "https://2.test/",
            "https://3.test/"
        ]
    );
    // Only the tab that had focus comes back loaded; the rest are
    // placeholders that load when shown.
    let focused = s.active_tab().unwrap();
    assert_eq!(focused.url.as_deref(), Some("https://3.test/"));
    assert_eq!(
        effects,
        [
            Effect::OpenTab {
                id: focused.id,
                private: false
            },
            Effect::LoadUrl(focused.id, "https://3.test/".into())
        ]
    );
    assert!(s.tabs()[..2].iter().all(|t| t.discarded));
    // The single close before it is its own step.
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(urls(&s).last(), Some(&"https://4.test/"));
    assert!(!s.can_reopen_closed_tab());
}

#[test]
fn reopened_pinned_tabs_come_back_pinned() {
    let (mut s, ids) = strip(3);
    pin(&mut s, ids[1]);
    s.apply(Command::CloseTab(ids[1])).unwrap();
    s.apply(Command::ReopenClosedTab).unwrap();
    assert!(s.tabs()[0].pinned);
    assert_eq!(s.tabs()[0].url.as_deref(), Some("https://1.test/"));
}

#[test]
fn private_tabs_closed_in_a_batch_are_not_remembered() {
    let mut s = BrowserState::default();
    let keep = open(&mut s, "https://a.test/");
    open_with(&mut s, "https://p.test/", true);
    s.apply(Command::CloseTabsToRight(keep)).unwrap();
    assert!(!s.can_reopen_closed_tab());
}

#[test]
fn a_batch_larger_than_the_memory_keeps_its_newest_tabs() {
    let (mut s, ids) = strip(MAX_CLOSED_TABS + 5);
    s.apply(Command::CloseTabsToRight(ids[0])).unwrap();
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(s.tabs().len(), 1 + MAX_CLOSED_TABS);
    assert_eq!(
        s.tabs().last().unwrap().url.as_deref(),
        Some(format!("https://{}.test/", MAX_CLOSED_TABS + 4).as_str())
    );
}

#[test]
fn arranging_an_unknown_tab_fails_and_changes_nothing() {
    let (mut s, _) = strip(2);
    let before = s.clone();
    for cmd in [
        Command::MoveTab {
            tab: TabId(99),
            to: 0,
        },
        Command::SetTabPinned {
            tab: TabId(99),
            pinned: true,
        },
        Command::DuplicateTab(TabId(99)),
        Command::CloseOtherTabs(TabId(99)),
        Command::CloseTabsToRight(TabId(99)),
    ] {
        assert_eq!(s.apply(cmd), Err(Error::UnknownTab(99)));
        assert_eq!(s, before);
    }
}

#[test]
fn restored_pinned_tabs_go_first() {
    let mut s = BrowserState::default();
    let tab = |url: &str, pinned| RestoredTab {
        url: url.into(),
        title: None,
        pinned,
    };
    s.apply(Command::RestoreTabs {
        tabs: vec![
            tab("https://a.test/", false),
            tab("https://b.test/", true),
            tab("https://c.test/", false),
        ],
        active: Some(0),
    })
    .unwrap();
    assert_eq!(
        urls(&s),
        ["https://b.test/", "https://a.test/", "https://c.test/"]
    );
    assert_eq!(
        s.active_tab().unwrap().url.as_deref(),
        Some("https://a.test/")
    );
}

#[test]
fn closing_others_wakes_a_discarded_kept_tab() {
    let (mut s, ids) = strip(3);
    s.apply(Command::DiscardTab(ids[0])).unwrap();
    let effects = s.apply(Command::CloseOtherTabs(ids[0])).unwrap();
    assert!(effects.contains(&Effect::OpenTab {
        id: ids[0],
        private: false
    }));
    assert!(!s.tabs()[0].discarded);
}

#[test]
fn regression_undo_puts_tabs_back_around_a_closed_private_tab() {
    let mut s = BrowserState::default();
    open_with(&mut s, "https://p.test/", true);
    open(&mut s, "https://a.test/");
    let k = open(&mut s, "https://k.test/");
    s.apply(Command::CloseOtherTabs(k)).unwrap();
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(urls(&s), ["https://a.test/", "https://k.test/"]);
}

#[test]
fn regression_undo_of_a_batch_larger_than_the_memory_keeps_the_order() {
    let (mut s, ids) = strip(MAX_CLOSED_TABS + 6);
    let last = *ids.last().unwrap();
    s.apply(Command::CloseOtherTabs(last)).unwrap();
    s.apply(Command::ReopenClosedTab).unwrap();
    let got = urls(&s);
    let want: Vec<String> = (5..=MAX_CLOSED_TABS + 5)
        .map(|i| format!("https://{i}.test/"))
        .collect();
    assert_eq!(
        got, want,
        "the newest closed tabs, in order, before the kept one"
    );
}

#[test]
fn a_batch_undo_with_no_focused_tab_among_it_keeps_focus() {
    let (mut s, ids) = strip(4);
    s.apply(Command::ActivateTab(ids[0])).unwrap();
    s.apply(Command::CloseTabsToRight(ids[1])).unwrap();
    let effects = s.apply(Command::ReopenClosedTab).unwrap();
    assert!(effects.is_empty(), "nothing loads: {effects:?}");
    assert_eq!(s.active(), Some(ids[0]));
    assert_eq!(s.tabs().len(), 4);
}

#[test]
fn undo_past_the_tab_limit_is_refused_and_kept_for_later() {
    let (mut s, ids) = strip(3);
    s.apply(Command::CloseTabsToRight(ids[0])).unwrap();
    for i in 0..MAX_TABS - 2 {
        open(&mut s, &format!("https://x{i}.test/"));
    }
    let before = s.clone();
    assert_eq!(
        s.apply(Command::ReopenClosedTab),
        Err(Error::TooManyTabs { limit: MAX_TABS })
    );
    assert_eq!(s, before);
    s.apply(Command::CloseTab(s.active().unwrap())).unwrap();
    s.apply(Command::CloseTab(s.active().unwrap())).unwrap();
    // Two single closes reopen first; then the refused batch fits.
    s.apply(Command::ReopenClosedTab).unwrap();
    s.apply(Command::ReopenClosedTab).unwrap();
    assert!(s.can_reopen_closed_tab());
}

#[test]
fn forgotten_closed_tabs_cannot_be_reopened() {
    let (mut s, ids) = strip(3);
    s.apply(Command::CloseTabsToRight(ids[0])).unwrap();
    let gone = s.forget_closed_tabs(|url| url.contains("1.test"));
    assert_eq!(gone, 1);
    assert_eq!(s.forget_closed_tabs(|url| url.contains("1.test")), 0);
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(urls(&s), ["https://0.test/", "https://2.test/"]);
}

#[test]
fn closing_chosen_tabs_is_one_undo_and_skips_unknown_ids() {
    let (mut s, ids) = strip(5);
    s.apply(Command::ActivateTab(ids[0])).unwrap();
    let effects = s
        .apply(Command::CloseTabs(vec![ids[1], ids[3], TabId(999)]))
        .unwrap();
    assert_eq!(
        effects,
        [Effect::CloseTab(ids[1]), Effect::CloseTab(ids[3])]
    );
    assert_eq!(
        urls(&s),
        ["https://0.test/", "https://2.test/", "https://4.test/"]
    );
    assert_eq!(s.active(), Some(ids[0]));
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(s.tabs().len(), 5);
    assert_eq!(urls(&s)[1], "https://1.test/");
    assert_eq!(urls(&s)[3], "https://3.test/");
}

#[test]
fn closing_chosen_tabs_including_the_active_one_focuses_its_neighbour() {
    let (mut s, ids) = strip(4);
    s.apply(Command::ActivateTab(ids[1])).unwrap();
    s.apply(Command::CloseTabs(vec![ids[1], ids[2]])).unwrap();
    assert_eq!(s.active(), Some(ids[3]));
    let (mut s, ids) = strip(3);
    s.apply(Command::CloseTabs(ids.clone())).unwrap();
    assert!(s.tabs().is_empty() && s.active().is_none());
    assert!(s.apply(Command::CloseTabs(Vec::new())).unwrap().is_empty());
}
