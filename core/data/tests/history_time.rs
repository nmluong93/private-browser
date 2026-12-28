//! Coarse visit times, clearing recent history and history expiry.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pb_data::{DataStore, HistoryRange, HistoryUpdate};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

const MIN: u64 = 60 * 1000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;
/// 13:20 past an hour, so rounding is visible.
const START: u64 = 1_700_000_000_000;

fn store() -> (DataStore, Arc<FakePlatform>) {
    let p = Arc::new(FakePlatform::new(START));
    let s = DataStore::open_in_memory(&InMemorySecureStore::default(), p.clone()).unwrap();
    (s, p)
}

fn visit(s: &mut DataStore, url: &str) {
    s.record(&[HistoryUpdate {
        url: url.into(),
        title: None,
        new_visit: true,
    }])
    .unwrap();
}

fn urls(s: &mut DataStore) -> Vec<String> {
    s.history(100, 0)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect()
}

#[test]
fn visit_times_are_kept_only_to_the_hour() {
    let (mut s, p) = store();
    assert_ne!(START % HOUR, 0);
    visit(&mut s, "https://a.test/");
    p.advance_ms(7 * MIN);
    visit(&mut s, "https://b.test/");
    for e in s.history(10, 0).unwrap() {
        assert_eq!(e.last_visit_ms, START - START % HOUR);
    }
}

#[test]
fn order_within_an_hour_still_follows_the_latest_visit() {
    let (mut s, p) = store();
    for url in ["https://a.test/", "https://b.test/", "https://c.test/"] {
        visit(&mut s, url);
        p.advance_ms(MIN);
    }
    // Going back to the first page moves it to the top.
    visit(&mut s, "https://a.test/");
    assert_eq!(
        urls(&mut s),
        ["https://a.test/", "https://c.test/", "https://b.test/"]
    );
}

#[test]
fn clearing_the_last_hour_keeps_older_pages_and_bookmarks() {
    let (mut s, p) = store();
    visit(&mut s, "https://old.test/");
    p.advance_ms(3 * HOUR);
    visit(&mut s, "https://recent.test/");
    visit(&mut s, "https://marked.test/");
    s.add_bookmark("https://marked.test/", Some("Marked"))
        .unwrap();
    s.warm_up().unwrap();

    assert_eq!(s.clear_history_range(HistoryRange::LastHour).unwrap(), 2);
    assert_eq!(urls(&mut s), ["https://old.test/"]);
    // Gone from suggestions too, except as a bookmark.
    assert!(s.suggest("recent", 5).unwrap().is_empty());
    let marked = s.suggest("marked", 5).unwrap();
    assert!(marked.len() == 1 && marked[0].bookmarked);
    // Nothing left in range: nothing to do.
    assert_eq!(s.clear_history_range(HistoryRange::LastHour).unwrap(), 0);
}

#[test]
fn clearing_a_range_never_keeps_a_page_from_inside_it() {
    let (mut s, p) = store();
    visit(&mut s, "https://edge.test/");
    // 59 minutes later the visit is still inside "last hour", even though
    // its stored time was rounded down.
    p.advance_ms(59 * MIN);
    assert_eq!(s.clear_history_range(HistoryRange::LastHour).unwrap(), 1);
}

#[test]
fn clearing_everything_is_clearing_all_history() {
    let (mut s, p) = store();
    visit(&mut s, "https://a.test/");
    p.advance_ms(40 * DAY);
    visit(&mut s, "https://b.test/");
    assert_eq!(s.clear_history_range(HistoryRange::Everything).unwrap(), 2);
    assert_eq!(s.history_len().unwrap(), 0);
}

#[test]
fn expiry_removes_only_pages_older_than_the_limit() {
    let (mut s, p) = store();
    visit(&mut s, "https://ancient.test/");
    p.advance_ms(20 * DAY);
    visit(&mut s, "https://recent.test/");
    s.warm_up().unwrap();
    p.advance_ms(15 * DAY);

    assert_eq!(s.expire_history(30 * DAY).unwrap(), 1);
    assert_eq!(urls(&mut s), ["https://recent.test/"]);
    assert!(s.suggest("ancient", 5).unwrap().is_empty());
}

#[test]
fn expiry_never_removes_a_page_early() {
    let (mut s, p) = store();
    visit(&mut s, "https://a.test/");
    // Exactly at the limit, and just past it but within the rounding hour:
    // kept. Past the whole hour: removed.
    p.advance_ms(7 * DAY);
    assert_eq!(s.expire_history(7 * DAY).unwrap(), 0);
    p.advance_ms(HOUR - START % HOUR - 1);
    assert_eq!(s.expire_history(7 * DAY).unwrap(), 0);
    p.advance_ms(1);
    assert_eq!(s.expire_history(7 * DAY).unwrap(), 1);
}

#[test]
fn expiry_with_a_limit_longer_than_the_clock_does_nothing() {
    let (mut s, _) = store();
    visit(&mut s, "https://a.test/");
    assert_eq!(s.expire_history(u64::MAX).unwrap(), 0);
    assert_eq!(s.history_len().unwrap(), 1);
}
