//! "Forget this site" and the crash-safe Burn marker.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use pb_data::{DataStore, Error, HistoryUpdate};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

const START: u64 = 1_700_000_000_000;

fn store() -> DataStore {
    DataStore::open_in_memory(
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(START)),
    )
    .unwrap()
}

fn visit(url: &str) -> HistoryUpdate {
    HistoryUpdate {
        url: url.into(),
        title: Some("Page".into()),
        new_visit: true,
    }
}

fn urls(s: &mut DataStore) -> Vec<String> {
    let mut u: Vec<String> = s
        .history(100, 0)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect();
    u.sort();
    u
}

#[test]
fn forgetting_a_site_removes_it_and_its_subdomains_only() {
    let mut s = store();
    s.record(&[
        visit("https://example.com/a"),
        visit("https://www.example.com/b"),
        visit("https://shop.example.com:8443/c?q=1"),
        visit("https://badexample.com/"),
        visit("https://other.test/?ref=example.com"),
    ])
    .unwrap();
    assert_eq!(s.forget_site("example.com").unwrap(), 3);
    assert_eq!(
        urls(&mut s),
        [
            "https://badexample.com/",
            "https://other.test/?ref=example.com"
        ]
    );
}

#[test]
fn forgetting_a_site_keeps_its_bookmarks_and_updates_suggestions() {
    let mut s = store();
    s.warm_up().unwrap();
    s.record(&[visit("https://news.example/story")]).unwrap();
    s.add_bookmark("https://news.example/", Some("News"))
        .unwrap();
    s.forget_site("news.example").unwrap();
    assert!(s.is_bookmarked("https://news.example/").unwrap());
    let found = s.suggest("news", 10).unwrap();
    assert!(
        found.iter().all(|f| f.bookmarked),
        "history suggestion left"
    );
    assert_eq!(found.len(), 1);
}

#[test]
fn forgetting_needs_a_host_name() {
    let mut s = store();
    s.record(&[visit("https://a.test/")]).unwrap();
    for bad in ["", "a b", "*.test", "a/b"] {
        assert_eq!(s.forget_site(bad), Err(Error::InvalidSite), "{bad:?}");
    }
    assert_eq!(s.history_len().unwrap(), 1);
}

#[test]
fn forgetting_an_unknown_site_removes_nothing() {
    let mut s = store();
    s.record(&[visit("https://a.test/")]).unwrap();
    assert_eq!(s.forget_site("b.test").unwrap(), 0);
    assert_eq!(s.history_len().unwrap(), 1);
}

/// A file path unique to this test, removed when dropped.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let db = Self(
            std::env::temp_dir().join(format!("pb-data-burn-{}-{name}.db", std::process::id())),
        );
        db.cleanup();
        db
    }

    fn cleanup(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = self.0.as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(p));
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[test]
fn a_burn_marker_survives_a_restart_until_the_burn_finishes() {
    let db = TempDb::new("marker");
    let secrets = InMemorySecureStore::default();
    let open = || DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
    let mut s = open();
    assert!(!s.burn_pending().unwrap());
    s.begin_burn().unwrap();
    s.begin_burn().unwrap();
    // The app stops here: the next launch still sees the burn.
    drop(s);
    let mut s = open();
    assert!(s.burn_pending().unwrap());
    s.clear_history().unwrap();
    assert!(s.burn_pending().unwrap(), "only finish_burn clears it");
    s.finish_burn().unwrap();
    drop(s);
    assert!(!open().burn_pending().unwrap());
}
