//! "Close duplicate tabs": which tabs show a page another tab shows.

#![allow(clippy::unwrap_used)]

use pb_ports::TabId;
use pb_state::{BrowserState, Command};

fn open(s: &mut BrowserState, url: Option<&str>, private: bool) -> TabId {
    s.apply(Command::OpenTab {
        url: url.map(Into::into),
        private,
    })
    .unwrap();
    s.active().unwrap()
}

#[test]
fn later_copies_of_a_page_are_duplicates_ignoring_fragments() {
    let mut s = BrowserState::default();
    open(&mut s, Some("https://a.test/x"), false);
    let b = open(&mut s, Some("https://b.test/"), false);
    let a2 = open(&mut s, Some("https://a.test/x#top"), false);
    open(&mut s, Some("https://a.test/y"), false);
    s.apply(Command::ActivateTab(b)).unwrap();
    assert_eq!(s.duplicate_tabs(false), [a2]);
}

#[test]
fn the_active_tab_stays_and_its_earlier_copies_go() {
    let mut s = BrowserState::default();
    let first = open(&mut s, Some("https://a.test/"), false);
    open(&mut s, Some("https://b.test/"), false);
    let active = open(&mut s, Some("https://a.test/"), false);
    assert_eq!(s.active(), Some(active));
    assert_eq!(s.duplicate_tabs(false), [first]);
}

#[test]
fn pinned_tabs_stay_and_win_over_unpinned_copies() {
    let mut s = BrowserState::default();
    let plain = open(&mut s, Some("https://a.test/"), false);
    let pinned = open(&mut s, Some("https://a.test/"), false);
    s.apply(Command::SetTabPinned {
        tab: pinned,
        pinned: true,
    })
    .unwrap();
    open(&mut s, Some("https://front.test/"), false);
    assert_eq!(s.duplicate_tabs(false), [plain]);
}

#[test]
fn each_mode_lists_only_its_own_duplicates() {
    let mut s = BrowserState::default();
    open(&mut s, Some("https://a.test/"), false);
    open(&mut s, Some("https://a.test/"), true);
    let later = open(&mut s, Some("https://a.test/"), true);
    open(&mut s, None, false);
    open(&mut s, None, false);
    open(&mut s, Some("https://front.test/"), false);
    assert!(
        s.duplicate_tabs(false).is_empty(),
        "blank tabs are not pages"
    );
    assert_eq!(s.duplicate_tabs(true), [later]);
}

#[test]
fn regression_app_routes_in_the_fragment_are_different_pages() {
    let mut s = BrowserState::default();
    open(&mut s, Some("https://app.test/#/inbox"), false);
    open(&mut s, Some("https://app.test/#/settings"), false);
    open(&mut s, Some("https://app.test/#!/a"), false);
    let same = open(&mut s, Some("https://app.test/#/inbox"), false);
    open(&mut s, Some("https://front.test/"), false);
    assert_eq!(s.duplicate_tabs(false), [same]);
}

#[test]
fn closing_the_duplicates_is_one_undoable_batch() {
    let mut s = BrowserState::default();
    for _ in 0..3 {
        open(&mut s, Some("https://a.test/"), false);
    }
    let dups = s.duplicate_tabs(false);
    assert_eq!(dups.len(), 2);
    s.apply(Command::CloseTabs(dups)).unwrap();
    assert_eq!(s.tabs().len(), 1);
    assert!(s.duplicate_tabs(false).is_empty());
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(s.tabs().len(), 3);
}
