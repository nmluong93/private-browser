//! What history and time-based clearing leave in the files on disk.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pb_data::{DataStore, HistoryRange, HistoryUpdate};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

const HOUR: u64 = 60 * 60 * 1000;
const DAY: u64 = 24 * HOUR;
const START: u64 = 1_700_000_000_000;

/// A file path unique to this test, removed when dropped.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pb-data-disk-{}-{name}.db", std::process::id()));
        let db = Self(path);
        db.cleanup();
        db
    }

    fn cleanup(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(with_suffix(&self.0, suffix));
        }
    }

    /// The database file and its write-ahead log, as one byte string.
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = std::fs::read(&self.0).unwrap();
        bytes.extend(std::fs::read(with_suffix(&self.0, "-wal")).unwrap_or_default());
        bytes
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// SQLite stores these times as 6-byte big-endian integers.
fn stored_form(ms: u64) -> [u8; 6] {
    let b = ms.to_be_bytes();
    [b[2], b[3], b[4], b[5], b[6], b[7]]
}

/// How many of `times` (those not on an hour) appear in `bytes`; one pass.
fn exact_times_left(bytes: &[u8], times: &[u64]) -> usize {
    let wanted: std::collections::HashSet<[u8; 6]> = times
        .iter()
        .filter(|&&t| t % HOUR != 0)
        .map(|&t| stored_form(t))
        .collect();
    let found: std::collections::HashSet<&[u8]> =
        bytes.windows(6).filter(|w| wanted.contains(*w)).collect();
    found.len()
}

fn visit(url: &str) -> HistoryUpdate {
    HistoryUpdate {
        url: url.into(),
        title: None,
        new_visit: true,
    }
}

/// A version 1 database, as the previous release wrote it, with
/// `pages` history rows and one bookmark at exact, scattered times.
fn version_1_file(path: &Path, pages: u64) -> Vec<u64> {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.pragma_update(None, "secure_delete", "ON").unwrap();
    conn.execute_batch(
        "CREATE TABLE history (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
             url BLOB NOT NULL, title BLOB, visits INTEGER NOT NULL,
             last_visit INTEGER NOT NULL);
         CREATE INDEX history_by_time ON history(last_visit);
         CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
             url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
         PRAGMA user_version = 1;",
    )
    .unwrap();
    // Scattered, not in time order, so rows and index pages get rewritten
    // all over the file. Every time has minutes, seconds and milliseconds.
    let times: Vec<u64> = (0..pages)
        .map(|n| START + (n * 7_919 % pages) * 61_237 + 1)
        .collect();
    let tx = conn.unchecked_transaction().unwrap();
    for (n, t) in times.iter().enumerate() {
        tx.execute(
            "INSERT INTO history (url_key, url, visits, last_visit) VALUES (?1, x'00', 1, ?2)",
            rusqlite::params![(n as u64).to_be_bytes(), *t as i64],
        )
        .unwrap();
    }
    let created = START + 123_457;
    tx.execute(
        "INSERT INTO bookmarks (url_key, url, created) VALUES (x'01', x'00', ?1)",
        [created as i64],
    )
    .unwrap();
    tx.commit().unwrap();
    let mut all = times;
    all.push(created);
    all
}

#[test]
fn regression_an_upgrade_leaves_no_exact_time_in_the_files() {
    let db = TempDb::new("upgrade");
    let times = version_1_file(&db.0, 2_000);
    assert!(contains(&db.bytes(), &stored_form(times[0])), "test setup");
    let s = DataStore::open(
        &db.0,
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(START)),
    )
    .unwrap();
    assert_eq!(
        exact_times_left(&db.bytes(), &times),
        0,
        "exact times on disk"
    );
    assert_eq!(s.history_len().unwrap(), 2_000);
}

#[test]
fn regression_an_interrupted_upgrade_cleanup_runs_again() {
    let db = TempDb::new("interrupted");
    let times = version_1_file(&db.0, 300);
    {
        // The schema change committed, but the app died before the file
        // was rebuilt.
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE history ADD COLUMN seq INTEGER NOT NULL DEFAULT 0;
             UPDATE history SET last_visit = last_visit - last_visit % 3600000;
             UPDATE bookmarks SET created = created - created % 3600000;
             CREATE INDEX history_by_seq ON history(seq);
             CREATE TABLE pending_scrub (x INTEGER);
             PRAGMA user_version = 2;
             COMMIT;",
        )
        .unwrap();
    }
    let _s = DataStore::open(
        &db.0,
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(START)),
    )
    .unwrap();
    assert_eq!(
        exact_times_left(&db.bytes(), &times),
        0,
        "exact times on disk"
    );
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    let pending: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'pending_scrub')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!pending);
}

#[test]
fn bookmark_times_are_kept_only_to_the_hour() {
    let db = TempDb::new("bookmark");
    let p = Arc::new(FakePlatform::new(START));
    let mut s = DataStore::open(&db.0, &InMemorySecureStore::default(), p).unwrap();
    s.add_bookmark("https://a.test/", None).unwrap();
    assert_eq!(s.bookmarks().unwrap()[0].created_ms, START - START % HOUR);
    assert!(!contains(&db.bytes(), &stored_form(START)));
}

/// URL ciphertexts of every history row, read straight from the file.
fn ciphertexts(db: &TempDb) -> Vec<Vec<u8>> {
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    let mut stmt = conn.prepare("SELECT url FROM history").unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn regression_cleared_recent_and_expired_pages_leave_no_trace_on_disk() {
    let db = TempDb::new("ranges");
    let p = Arc::new(FakePlatform::new(START));
    let mut s = DataStore::open(&db.0, &InMemorySecureStore::default(), p.clone()).unwrap();
    s.record(&[visit("https://old.test/")]).unwrap();
    let old = ciphertexts(&db);
    p.advance_ms(60 * DAY);
    s.record(&[visit("https://recent.test/")]).unwrap();
    let both = ciphertexts(&db);
    let recent: Vec<_> = both.iter().filter(|c| !old.contains(c)).cloned().collect();

    assert_eq!(s.clear_history_range(HistoryRange::LastHour).unwrap(), 1);
    assert_eq!(s.expire_history(30 * DAY).unwrap(), 1);
    let bytes = db.bytes();
    for c in old.iter().chain(&recent) {
        assert!(!contains(&bytes, c), "removed page survives on disk");
    }
}

#[test]
fn regression_expiry_scrubs_the_log_even_when_nothing_is_old_enough() {
    // A scrub that failed after an earlier delete must be retried by the
    // next expiry, which may find nothing more to remove.
    let db = TempDb::new("rescrub");
    let p = Arc::new(FakePlatform::new(START));
    let mut s = DataStore::open(&db.0, &InMemorySecureStore::default(), p).unwrap();
    s.record(&[visit("https://a.test/")]).unwrap();
    let wal = with_suffix(&db.0, "-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0, "test setup");
    assert_eq!(s.expire_history(30 * DAY).unwrap(), 0);
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
}

/// Columns of the history table and whether it has a row id.
fn history_layout(path: &Path) -> (Vec<String>, bool) {
    let conn = rusqlite::Connection::open(path).unwrap();
    let columns = conn
        .prepare("SELECT name FROM pragma_table_info('history')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let has_rowid = conn
        .query_row("SELECT rowid FROM history LIMIT 1", [], |_| Ok(()))
        .is_ok();
    (columns, has_rowid)
}

#[test]
fn the_file_shows_no_visit_count_and_no_visit_order() {
    let db = TempDb::new("meta");
    let secrets = InMemorySecureStore::default();
    {
        let mut s = DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
        // One page visited many times, then others in a known order.
        let mut visits = vec![visit("https://often.test/"); 40];
        visits.extend(["https://a.test/", "https://b.test/", "https://c.test/"].map(visit));
        s.record(&visits).unwrap();
    }
    let (columns, has_rowid) = history_layout(&db.0);
    assert_eq!(columns, ["url_key", "url", "title", "meta", "last_visit"]);
    assert!(!has_rowid, "a row id keeps first-visit order");
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    // Every sealed count has the same size, whatever the count.
    let sizes: Vec<i64> = conn
        .prepare("SELECT DISTINCT length(meta) FROM history")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(sizes.len(), 1);
    drop(conn);

    // The store still knows both, and the order survives a reopen.
    let mut s = DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
    let h = s.history(10, 0).unwrap();
    let urls: Vec<&str> = h.iter().map(|e| e.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://c.test/",
            "https://b.test/",
            "https://a.test/",
            "https://often.test/"
        ]
    );
    assert_eq!(h[3].visits, 40);
    s.record(&[visit("https://a.test/")]).unwrap();
    let h = s.history(2, 0).unwrap();
    assert_eq!(h[0].url, "https://a.test/");
    assert_eq!(h[0].visits, 2);
    assert_eq!(h[1].url, "https://c.test/");
    assert_eq!(
        s.history(10, 1).unwrap().len(),
        3,
        "offset skips the newest"
    );
}

#[test]
fn regression_an_upgrade_from_version_2_seals_counts_and_order() {
    let db = TempDb::new("v2");
    let times = version_1_file(&db.0, 500);
    {
        // The previous release's schema, with clear counts and order.
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "ALTER TABLE history ADD COLUMN seq INTEGER NOT NULL DEFAULT 0;
             UPDATE history SET seq = id, visits = 7,
                 last_visit = last_visit - last_visit % 3600000;
             UPDATE bookmarks SET created = created - created % 3600000;
             CREATE INDEX history_by_seq ON history(seq);
             PRAGMA user_version = 2;",
        )
        .unwrap();
    }
    let s = DataStore::open(
        &db.0,
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(START)),
    )
    .unwrap();
    assert_eq!(s.history_len().unwrap(), 500);
    drop(s);
    let (columns, has_rowid) = history_layout(&db.0);
    assert!(
        !columns
            .iter()
            .any(|c| c == "visits" || c == "seq" || c == "id")
    );
    assert!(!has_rowid);
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    let leftovers: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('history_v2', 'pending_scrub', 'history_by_seq')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leftovers, 0, "old table, index or pending cleanup left");
    assert_eq!(exact_times_left(&db.bytes(), &times), 0);
}

/// Pages ranked by where their sealed `meta` sits in the database file.
fn placement(db: &TempDb) -> Vec<usize> {
    // Callers close the store first, which checkpoints the log into the file.
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    let metas: Vec<(Vec<u8>, Vec<u8>)> = conn
        .prepare("SELECT url_key, meta FROM history")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(conn);
    let file = std::fs::read(&db.0).unwrap();
    let mut by_offset: Vec<(usize, Vec<u8>)> = metas
        .into_iter()
        .map(|(key, meta)| {
            let at = file.windows(meta.len()).position(|w| w == meta).unwrap();
            (at, key)
        })
        .collect();
    by_offset.sort();
    // Rank of each page, by its key, so two files can be compared.
    let mut sorted: Vec<&Vec<u8>> = by_offset.iter().map(|(_, k)| k).collect();
    sorted.sort();
    by_offset
        .iter()
        .map(|(_, k)| sorted.iter().position(|s| *s == k).unwrap())
        .collect()
}

#[test]
fn regression_compaction_removes_write_order_from_row_placement() {
    let secrets = InMemorySecureStore::default();
    let urls: Vec<String> = (0..24).map(|n| format!("https://page{n}.test/")).collect();
    // The same pages, under the same key, written in two different orders.
    let write = |name: &str, order: &[usize]| {
        let db = TempDb::new(name);
        {
            let mut s =
                DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
            for &i in order {
                s.record(&[visit(&urls[i])]).unwrap();
            }
        }
        db
    };
    let forward: Vec<usize> = (0..urls.len()).collect();
    let backward: Vec<usize> = (0..urls.len()).rev().collect();
    let a = write("place-a", &forward);
    let b = write("place-b", &backward);
    assert_ne!(
        placement(&a),
        placement(&b),
        "test setup: placement follows write order before compaction"
    );
    for db in [&a, &b] {
        let mut s = DataStore::open(&db.0, &secrets, Arc::new(FakePlatform::new(START))).unwrap();
        s.compact().unwrap();
        assert_eq!(
            std::fs::metadata(with_suffix(&db.0, "-wal")).map_or(0, |m| m.len()),
            0,
            "the log is truncated"
        );
        assert_eq!(s.history_len().unwrap(), urls.len());
    }
    assert_eq!(
        placement(&a),
        placement(&b),
        "after compaction, placement depends only on the pages"
    );
}
