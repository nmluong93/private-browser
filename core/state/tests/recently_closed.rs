//! The "recently closed" list: closed tabs newest first, reopening any
//! one of them, and clearing the list.

#![allow(clippy::unwrap_used)]

use pb_ports::TabId;
use pb_state::{BrowserState, Command, Effect, Error, MAX_CLOSED_TABS};

fn open(s: &mut BrowserState, url: &str, private: bool) -> TabId {
    s.apply(Command::OpenTab {
        url: Some(url.into()),
        private,
    })
    .unwrap();
    s.active().unwrap()
}

fn urls(s: &BrowserState) -> Vec<String> {
    s.tabs()
        .iter()
        .map(|t| t.url.clone().unwrap_or_default())
        .collect()
}

fn closed(s: &BrowserState) -> Vec<String> {
    s.recently_closed(usize::MAX)
        .into_iter()
        .map(|c| c.url)
        .collect()
}

#[test]
fn closed_tabs_are_listed_newest_first_without_private_tabs() {
    let mut s = BrowserState::default();
    let a = open(&mut s, "https://a.test/", false);
    let b = open(&mut s, "https://b.test/", false);
    let p = open(&mut s, "https://p.test/", true);
    open(&mut s, "https://keep.test/", false);
    for t in [a, p, b] {
        s.apply(Command::CloseTab(t)).unwrap();
    }
    assert_eq!(closed(&s), ["https://b.test/", "https://a.test/"]);
    assert_eq!(s.recently_closed(1).len(), 1);
    assert!(s.recently_closed(0).is_empty());
}

#[test]
fn reopening_one_entry_brings_it_back_focused_where_it_was() {
    let mut s = BrowserState::default();
    let a = open(&mut s, "https://a.test/", false);
    let b = open(&mut s, "https://b.test/", false);
    open(&mut s, "https://c.test/", false);
    s.apply(Command::CloseTab(a)).unwrap();
    s.apply(Command::CloseTab(b)).unwrap();
    // Position 1 is a.test, the older one.
    let effects = s.apply(Command::ReopenClosedTabAt(1)).unwrap();
    let id = s.active().unwrap();
    assert_eq!(urls(&s), ["https://a.test/", "https://c.test/"]);
    assert!(effects.contains(&Effect::LoadUrl(id, "https://a.test/".into())));
    assert_eq!(closed(&s), ["https://b.test/"]);
}

#[test]
fn reopening_one_tab_of_a_batch_leaves_the_rest_closed() {
    let mut s = BrowserState::default();
    let keep = open(&mut s, "https://keep.test/", false);
    open(&mut s, "https://x.test/", false);
    open(&mut s, "https://y.test/", false);
    s.apply(Command::CloseOtherTabs(keep)).unwrap();
    assert_eq!(closed(&s), ["https://y.test/", "https://x.test/"]);
    s.apply(Command::ReopenClosedTabAt(0)).unwrap();
    assert_eq!(urls(&s), ["https://keep.test/", "https://y.test/"]);
    // Undo now brings back the rest of the batch.
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(
        urls(&s),
        ["https://keep.test/", "https://x.test/", "https://y.test/"]
    );
}

#[test]
fn regression_reopening_one_tab_of_a_batch_keeps_the_order_when_the_kept_tab_is_last() {
    let mut s = BrowserState::default();
    open(&mut s, "https://x.test/", false);
    open(&mut s, "https://y.test/", false);
    let keep = open(&mut s, "https://keep.test/", false);
    s.apply(Command::CloseOtherTabs(keep)).unwrap();
    s.apply(Command::ReopenClosedTabAt(0)).unwrap();
    assert_eq!(urls(&s), ["https://y.test/", "https://keep.test/"]);
    s.apply(Command::ReopenClosedTab).unwrap();
    assert_eq!(
        urls(&s),
        ["https://x.test/", "https://y.test/", "https://keep.test/"]
    );
}

#[test]
fn a_position_past_the_list_is_refused_and_changes_nothing() {
    let mut s = BrowserState::default();
    let a = open(&mut s, "https://a.test/", false);
    open(&mut s, "https://b.test/", false);
    s.apply(Command::CloseTab(a)).unwrap();
    for bad in [1, usize::MAX] {
        assert_eq!(
            s.apply(Command::ReopenClosedTabAt(bad)),
            Err(Error::NothingToReopen)
        );
    }
    assert_eq!(closed(&s), ["https://a.test/"]);
}

#[test]
fn clearing_the_list_ends_undo() {
    let mut s = BrowserState::default();
    for i in 0..(MAX_CLOSED_TABS + 3) {
        let t = open(&mut s, &format!("https://{i}.test/"), false);
        s.apply(Command::CloseTab(t)).unwrap();
    }
    assert_eq!(s.recently_closed(usize::MAX).len(), MAX_CLOSED_TABS);
    assert!(s.apply(Command::ClearClosedTabs).unwrap().is_empty());
    assert!(closed(&s).is_empty());
    assert!(!s.can_reopen_closed_tab());
    assert_eq!(
        s.apply(Command::ReopenClosedTab),
        Err(Error::NothingToReopen)
    );
}

#[test]
fn debug_output_hides_closed_pages() {
    let mut s = BrowserState::default();
    let a = open(&mut s, "https://secret.test/", false);
    open(&mut s, "https://b.test/", false);
    s.apply(Command::CloseTab(a)).unwrap();
    let shown = format!("{:?}", s.recently_closed(5));
    assert!(!shown.contains("secret"), "{shown}");
}
