//! The in-memory visit order (ADR 0016) stays in step with the file on
//! every path, and an upgrade keeps real counts and order.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use pb_data::{DataStore, HistoryRange, HistoryUpdate, MAX_HISTORY};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

const START: u64 = 1_700_000_000_000;
const HOUR: u64 = 60 * 60 * 1000;

fn visit(url: &str) -> HistoryUpdate {
    HistoryUpdate {
        url: url.into(),
        title: None,
        new_visit: true,
    }
}

fn urls(s: &mut DataStore, limit: usize, offset: usize) -> Vec<String> {
    s.history(limit, offset)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect()
}

fn page(n: usize) -> String {
    format!("https://p{n}.test/")
}

#[test]
fn deletes_and_clears_keep_listing_and_eviction_in_step() {
    let p = Arc::new(FakePlatform::new(START));
    let mut s = DataStore::open_in_memory(&InMemorySecureStore::default(), p.clone()).unwrap();
    s.record(&[visit(&page(0)), visit(&page(1)), visit(&page(2))])
        .unwrap();
    s.warm_up().unwrap();
    s.delete_history(&page(1)).unwrap();
    assert_eq!(urls(&mut s, 10, 0), [page(2), page(0)]);
    assert_eq!(urls(&mut s, 1, 1), [page(0)], "no stale key shifts offsets");

    // An old page expires; a recent one is cleared by range.
    p.advance_ms(10 * HOUR);
    s.record(&[visit(&page(3))]).unwrap();
    s.record(&[visit(&page(8))]).unwrap();
    assert_eq!(s.expire_history(5 * HOUR).unwrap(), 2);
    assert_eq!(urls(&mut s, 10, 0), [page(8), page(3)]);
    assert_eq!(urls(&mut s, 1, 1), [page(3)]);
    s.record(&[visit(&page(4))]).unwrap();
    p.advance_ms(3 * HOUR);
    s.record(&[visit(&page(9))]).unwrap();
    s.clear_history_range(HistoryRange::LastHour).unwrap();
    assert_eq!(urls(&mut s, 1, 0), [page(4)], "cleared keys left the order");
    assert_eq!(urls(&mut s, 1, 2), [page(3)]);

    s.record(&[visit(&page(5))]).unwrap();
    s.clear_history().unwrap();
    s.record(&[visit(&page(6)), visit(&page(7))]).unwrap();
    assert_eq!(urls(&mut s, 10, 0), [page(7), page(6)]);
}

#[test]
fn eviction_at_the_limit_drops_only_the_oldest_after_deletes() {
    let p = Arc::new(FakePlatform::new(START));
    let mut s = DataStore::open_in_memory(&InMemorySecureStore::default(), p).unwrap();
    let all: Vec<_> = (0..MAX_HISTORY).map(|n| visit(&page(n))).collect();
    s.record(&all).unwrap();
    s.warm_up().unwrap();
    // Free one slot, then add two pages: exactly one old page must go,
    // and it must be the oldest still stored.
    s.delete_history(&page(5)).unwrap();
    s.record(&[visit("https://new1.test/"), visit("https://new2.test/")])
        .unwrap();
    assert_eq!(s.history_len().unwrap(), MAX_HISTORY);
    let oldest = urls(&mut s, 2, MAX_HISTORY - 2);
    assert_eq!(oldest, [page(2), page(1)], "page 0 is the one evicted");
    assert_eq!(
        urls(&mut s, 2, 0),
        ["https://new2.test/", "https://new1.test/"]
    );
}

/// A file path unique to this test, removed when dropped.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pb-data-order-{}-{name}.db", std::process::id()));
        let db = Self(path);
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
fn regression_a_version_2_file_upgrades_with_its_real_counts_and_order() {
    let db = TempDb::new("v2-real");
    let secrets = InMemorySecureStore::default();
    {
        // Real encrypted pages, written by this release...
        let mut s = DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
        s.record(&[
            visit("https://a.test/"),
            visit("https://b.test/"),
            visit("https://c.test/"),
        ])
        .unwrap();
    }
    {
        // ...turned back into the previous release's schema, with clear
        // counts and an order that differs from key order.
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "CREATE TABLE old (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, visits INTEGER NOT NULL,
                 last_visit INTEGER NOT NULL, seq INTEGER NOT NULL DEFAULT 0);
             INSERT INTO old (url_key, url, title, visits, last_visit)
                 SELECT url_key, url, title, 0, last_visit FROM history;
             DROP TABLE history;
             ALTER TABLE old RENAME TO history;
             CREATE INDEX history_by_time ON history(last_visit);
             CREATE INDEX history_by_seq ON history(seq);
             DROP TABLE bookmarks;
             DROP TABLE bookmark_folders;
             CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
             PRAGMA user_version = 2;",
        )
        .unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        let keys: Vec<Vec<u8>> = conn
            .prepare("SELECT url_key FROM history ORDER BY url_key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        // An order that is not key order (2, 3, 1), with a count that
        // says which place each row had.
        for (key, seq) in keys.iter().zip([2i64, 3, 1]) {
            conn.execute(
                "UPDATE history SET seq = ?1, visits = ?2 WHERE url_key = ?3",
                rusqlite::params![seq, seq * 10, key],
            )
            .unwrap();
        }
    }
    let mut s = DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
    let h = s.history(10, 0).unwrap();
    assert_eq!(h.len(), 3);
    let counts: Vec<u32> = h.iter().map(|e| e.visits).collect();
    assert_eq!(counts, [30, 20, 10], "newest first, counts kept");
}
