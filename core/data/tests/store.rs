//! The data store end to end, on in-memory and on-disk SQLite.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use pb_data::{DataStore, Error, HistoryUpdate, MAX_HISTORY, MAX_URL_BYTES};
use pb_ports::SecureStore;
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

fn platform() -> Arc<FakePlatform> {
    Arc::new(FakePlatform::new(1_700_000_000_000))
}

fn store() -> (DataStore, Arc<FakePlatform>) {
    let p = platform();
    let s = DataStore::open_in_memory(&InMemorySecureStore::default(), p.clone()).unwrap();
    (s, p)
}

fn visit(url: &str, title: Option<&str>) -> HistoryUpdate {
    HistoryUpdate {
        url: url.into(),
        title: title.map(str::to_owned),
        new_visit: true,
    }
}

/// A file path unique to this test, removed when dropped.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pb-data-{}-{name}.db", std::process::id()));
        let db = Self(path);
        db.cleanup();
        db
    }

    fn cleanup(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = self.0.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[test]
fn visits_are_counted_and_listed_most_recent_first() {
    let (mut s, p) = store();
    s.record(&[visit("https://a.test/", Some("A"))]).unwrap();
    p.advance_ms(1_000);
    s.record(&[visit("https://b.test/", None)]).unwrap();
    p.advance_ms(1_000);
    s.record(&[visit("https://a.test/", None)]).unwrap();

    let h = s.history(10, 0).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].url, "https://a.test/");
    assert_eq!(h[0].visits, 2);
    assert_eq!(
        h[0].title.as_deref(),
        Some("A"),
        "a visit without title keeps it"
    );
    assert_eq!(h[1].url, "https://b.test/");
    assert_eq!(s.history(10, 1).unwrap().len(), 1);
}

#[test]
fn a_late_title_updates_the_page_without_counting_a_visit() {
    let (mut s, _) = store();
    s.record(&[visit("https://a.test/", None)]).unwrap();
    s.record(&[HistoryUpdate {
        url: "https://a.test/".into(),
        title: Some("Late".into()),
        new_visit: false,
    }])
    .unwrap();
    // A title for a page not in history adds nothing.
    s.record(&[HistoryUpdate {
        url: "https://never.test/".into(),
        title: Some("X".into()),
        new_visit: false,
    }])
    .unwrap();
    let h = s.history(10, 0).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].visits, 1);
    assert_eq!(h[0].title.as_deref(), Some("Late"));
}

#[test]
fn history_is_bounded_and_forgets_the_oldest_pages() {
    let (mut s, p) = store();
    let updates: Vec<_> = (0..MAX_HISTORY + 5)
        .map(|n| visit(&format!("https://s{n}.test/"), None))
        .collect();
    for chunk in updates.chunks(1_000) {
        s.record(chunk).unwrap();
        p.advance_ms(1);
    }
    assert_eq!(s.history_len().unwrap(), MAX_HISTORY);
    s.warm_up().unwrap();
    p.advance_ms(1);
    s.record(&[visit("https://newest.test/", None)]).unwrap();
    assert_eq!(s.history_len().unwrap(), MAX_HISTORY);
    // Evicted pages leave the suggestions too.
    assert!(s.suggest("newest", 5).unwrap().len() == 1);
    let all = s.suggest("test", MAX_HISTORY + 10).unwrap();
    assert_eq!(all.len(), MAX_HISTORY);
}

#[test]
fn clearing_history_keeps_bookmarks() {
    let (mut s, _) = store();
    s.record(&[
        visit("https://a.test/", None),
        visit("https://b.test/", None),
    ])
    .unwrap();
    s.add_bookmark("https://b.test/", Some("B")).unwrap();
    s.clear_history().unwrap();
    assert_eq!(s.history_len().unwrap(), 0);
    assert_eq!(s.bookmarks().unwrap().len(), 1);
    let sugg = s.suggest("test", 5).unwrap();
    assert_eq!(sugg.len(), 1);
    assert!(sugg[0].bookmarked);
}

#[test]
fn deleting_one_page_removes_it_everywhere() {
    let (mut s, _) = store();
    s.record(&[
        visit("https://a.test/", None),
        visit("https://b.test/", None),
    ])
    .unwrap();
    s.warm_up().unwrap();
    s.delete_history("https://a.test/").unwrap();
    assert_eq!(s.history(10, 0).unwrap().len(), 1);
    assert_eq!(s.suggest("a.test", 5).unwrap().len(), 0);
}

#[test]
fn bookmarks_can_be_added_renamed_and_removed() {
    let (mut s, p) = store();
    s.add_bookmark("https://a.test/", Some("A")).unwrap();
    p.advance_ms(10);
    s.add_bookmark("https://b.test/", None).unwrap();
    s.add_bookmark("https://a.test/", Some("Renamed")).unwrap();
    let b = s.bookmarks().unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].url, "https://b.test/");
    assert_eq!(b[1].title.as_deref(), Some("Renamed"));
    assert!(s.is_bookmarked("https://a.test/").unwrap());
    assert!(s.remove_bookmark("https://a.test/").unwrap());
    assert!(!s.remove_bookmark("https://a.test/").unwrap());
    assert!(!s.is_bookmarked("https://a.test/").unwrap());
}

#[test]
fn oversized_pages_are_skipped_and_oversized_bookmarks_refused() {
    let (mut s, _) = store();
    let long = format!("https://a.test/{}", "a".repeat(MAX_URL_BYTES));
    // One oversized page is skipped; the rest of the batch is kept.
    s.record(&[visit(&long, None), visit("https://ok.test/", None)])
        .unwrap();
    assert_eq!(s.add_bookmark(&long, None), Err(Error::TooLong));
    assert_eq!(s.history_len().unwrap(), 1);
}

#[test]
fn suggestions_follow_writes_after_warm_up() {
    let (mut s, _) = store();
    s.warm_up().unwrap();
    s.record(&[visit("https://news.example/", Some("Daily News"))])
        .unwrap();
    s.add_bookmark("https://newsroom.test/", Some("Room"))
        .unwrap();
    let got = s.suggest("news", 5).unwrap();
    assert_eq!(got.len(), 2);
    assert!(
        got[0].bookmarked,
        "bookmarks rank first among equal matches"
    );
    assert_eq!(s.suggest("daily", 5).unwrap().len(), 1);
}

#[test]
fn the_file_on_disk_holds_no_url_or_title_in_clear() {
    let db = TempDb::new("clear");
    let secrets = InMemorySecureStore::default();
    {
        let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
        s.record(&[visit(
            "https://secret-site.test/inbox",
            Some("Secret Inbox"),
        )])
        .unwrap();
        s.add_bookmark("https://secret-bookmark.test/", Some("Secret Mark"))
            .unwrap();
    }
    let mut bytes = std::fs::read(&db.0).unwrap();
    let mut wal = db.0.clone().into_os_string();
    wal.push("-wal");
    bytes.extend(std::fs::read(wal).unwrap_or_default());
    for needle in [
        "secret-site",
        "Secret Inbox",
        "secret-bookmark",
        "Secret Mark",
    ] {
        assert!(
            !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "{needle} stored in clear"
        );
    }

    // Reopening with the same key reads everything back.
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    assert_eq!(
        s.history(10, 0).unwrap()[0].url,
        "https://secret-site.test/inbox"
    );
}

#[test]
fn data_is_unreadable_without_its_key() {
    let db = TempDb::new("key");
    {
        let mut s = DataStore::open(&db.0, &InMemorySecureStore::default(), platform()).unwrap();
        s.record(&[visit("https://a.test/", None)]).unwrap();
    }
    // A different secure store means a new random key.
    let mut other = DataStore::open(
        &db.0,
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(7)),
    )
    .unwrap();
    assert!(other.history(10, 0).unwrap().is_empty());
}

#[test]
fn a_database_from_a_newer_app_is_refused() {
    let db = TempDb::new("version");
    {
        let conn = rusqlite_open(&db.0);
        conn.pragma_update(None, "user_version", 9).unwrap();
    }
    assert_eq!(
        DataStore::open(&db.0, &InMemorySecureStore::default(), platform()).err(),
        Some(Error::UnsupportedVersion(9))
    );
}

#[test]
fn a_tampered_row_is_skipped_not_shown() {
    let db = TempDb::new("tamper");
    let secrets = InMemorySecureStore::default();
    {
        let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
        s.record(&[
            visit("https://a.test/", None),
            visit("https://b.test/", None),
        ])
        .unwrap();
    }
    {
        let conn = rusqlite_open(&db.0);
        // Copy one row's encrypted URL into the other: each is bound to
        // its own row.
        conn.execute_batch(
            "UPDATE history SET url = (SELECT url FROM history ORDER BY url_key DESC LIMIT 1)
             WHERE url_key = (SELECT url_key FROM history ORDER BY url_key LIMIT 1);",
        )
        .unwrap();
    }
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    let h = s.history(10, 0).unwrap();
    assert_eq!(h.len(), 1);
    assert!(["https://a.test/", "https://b.test/"].contains(&h[0].url.as_str()));
}

#[test]
fn forget_keeps_a_damaged_row_it_cannot_read_and_burn_removes_it() {
    let db = TempDb::new("tamper-forget");
    let secrets = InMemorySecureStore::default();
    {
        let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
        s.record(&[
            visit("https://a.test/", None),
            visit("https://b.test/", None),
        ])
        .unwrap();
    }
    let rows = |db: &TempDb| -> i64 {
        rusqlite_open(&db.0)
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
            .unwrap()
    };
    rusqlite_open(&db.0)
        .execute_batch(
            "UPDATE history SET url = (SELECT url FROM history ORDER BY url_key DESC LIMIT 1)
             WHERE url_key = (SELECT url_key FROM history ORDER BY url_key LIMIT 1);",
        )
        .unwrap();
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    let readable = s.history(10, 0).unwrap().remove(0).url;
    let site = readable
        .trim_start_matches("https://")
        .trim_end_matches('/');
    assert_eq!(s.forget_site(site).unwrap(), 1);
    assert_eq!(
        rows(&db),
        1,
        "the damaged row cannot be matched, so it stays"
    );
    s.clear_history().unwrap();
    assert_eq!(rows(&db), 0);
}

#[test]
fn a_moved_visit_count_is_skipped_not_shown() {
    let db = TempDb::new("tamper-meta");
    let secrets = InMemorySecureStore::default();
    {
        let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
        s.record(&[
            visit("https://a.test/", None),
            visit("https://b.test/", None),
        ])
        .unwrap();
    }
    {
        let conn = rusqlite_open(&db.0);
        // Visit count and order are bound to their row too.
        conn.execute_batch(
            "UPDATE history SET meta = (SELECT meta FROM history ORDER BY url_key DESC LIMIT 1)
             WHERE url_key = (SELECT url_key FROM history ORDER BY url_key LIMIT 1);",
        )
        .unwrap();
    }
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    assert_eq!(s.history(10, 0).unwrap().len(), 1);
    // Recording keeps working, and the damaged pages stay hidden until
    // they are visited again (which seals a fresh count).
    s.record(&[visit("https://c.test/", None)]).unwrap();
    assert_eq!(s.history(10, 0).unwrap()[0].url, "https://c.test/");
}

#[test]
fn a_secure_store_failure_is_reported() {
    struct Broken;
    impl SecureStore for Broken {
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>, pb_ports::PortError> {
            Err(pb_ports::PortError::Unsupported)
        }
        fn put(&self, _: &str, _: &[u8]) -> Result<(), pb_ports::PortError> {
            Err(pb_ports::PortError::Unsupported)
        }
        fn delete(&self, _: &str) -> Result<(), pb_ports::PortError> {
            Ok(())
        }
    }
    assert!(matches!(
        DataStore::open_in_memory(&Broken, platform()),
        Err(Error::Port(_))
    ));
}

fn rusqlite_open(path: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(path).unwrap()
}

#[test]
fn erasing_deletes_the_key_and_every_file() {
    let db = TempDb::new("erase");
    let secrets = InMemorySecureStore::default();
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    s.add_bookmark("https://a.test/", None).unwrap();
    s.erase(&secrets).unwrap();
    assert_eq!(secrets.get(pb_data::KEY_NAME).unwrap(), None);
    for suffix in ["", "-wal", "-shm"] {
        let mut p = db.0.clone().into_os_string();
        p.push(suffix);
        assert!(!std::path::Path::new(&p).exists(), "{suffix} left behind");
    }
    // A fresh store starts empty with a new key.
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    assert!(s.bookmarks().unwrap().is_empty());
}

#[test]
fn regression_cleared_history_is_not_left_in_the_write_ahead_log() {
    let db = TempDb::new("wal");
    let secrets = InMemorySecureStore::default();
    let mut s = DataStore::open(&db.0, &secrets, platform()).unwrap();
    s.record(&[
        visit("https://gone.test/", None),
        visit("https://one.test/", None),
    ])
    .unwrap();
    let ciphertexts = |s: &DataStore| -> Vec<Vec<u8>> {
        let _ = s;
        let conn = rusqlite_open(&db.0);
        let mut stmt = conn.prepare("SELECT url FROM history").unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let before = ciphertexts(&s);
    assert_eq!(before.len(), 2);
    s.delete_history("https://gone.test/").unwrap();
    s.clear_history().unwrap();

    let mut bytes = std::fs::read(&db.0).unwrap();
    let mut wal = db.0.clone().into_os_string();
    wal.push("-wal");
    bytes.extend(std::fs::read(wal).unwrap_or_default());
    for c in before {
        assert!(
            !bytes.windows(c.len()).any(|w| w == c.as_slice()),
            "deleted row survives on disk"
        );
    }
}
