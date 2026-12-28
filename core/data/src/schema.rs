//! Database schema and migrations.

use rusqlite::Connection;

use crate::Error;

/// Visit times are stored rounded down to the hour, so the file never
/// says when, to the minute, a page was opened (threat model T8). Order
/// within an hour comes from a visit counter instead.
pub(crate) const VISIT_TIME_PRECISION_MS: u64 = 60 * 60 * 1000;

const SCHEMA_VERSION: i64 = 4;

/// The current history table. No row id: rows are indexed by `url_key`
/// (keyed hash), so no stored value shows which page was first visited
/// first. Visit count and visit order are sealed in `meta` (threat model
/// T8, ADR 0016). Cell placement within pages still follows write order
/// until `DataStore::compact` rewrites the file.
const HISTORY_V3: &str = "
    CREATE TABLE history (
        url_key BLOB PRIMARY KEY,
        url BLOB NOT NULL,
        title BLOB,
        meta BLOB NOT NULL,
        last_visit INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX history_by_time ON history(last_visit);";

/// Bookmarks and folders, version 4. No row id; when each bookmark was
/// added, the bookmark order, each bookmark's folder and each folder's
/// parent are sealed in `meta` (threat model T8, ADR 0018). Folder ids are
/// random.
const BOOKMARKS_V4: &str = "
    CREATE TABLE bookmarks (
        url_key BLOB PRIMARY KEY,
        url BLOB NOT NULL,
        title BLOB,
        meta BLOB NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE bookmark_folders (
        id BLOB PRIMARY KEY,
        name BLOB NOT NULL,
        meta BLOB NOT NULL
    ) WITHOUT ROWID;";

/// Seals a history row's visit count and order: `(url_key, visits, seq)`.
pub(crate) type SealVisit<'a> = &'a dyn Fn(&[u8], u32, u64) -> Result<Vec<u8>, Error>;
/// Seals a bookmark's time and order: `(url_key, created_ms, seq)`.
pub(crate) type SealBookmark<'a> = &'a dyn Fn(&[u8], u64, u64) -> Result<Vec<u8>, Error>;

/// Seals what upgrades move out of the clear.
pub(crate) struct Sealers<'a> {
    pub(crate) visit: SealVisit<'a>,
    pub(crate) bookmark: SealBookmark<'a>,
}

/// Present while the file may still hold the exact times an upgrade
/// rewrote. Created in the upgrade's own transaction, dropped only after
/// the file is rebuilt, so an interrupted cleanup runs again on next open.
const PENDING: &str = "pending_scrub";

/// What [`migrate`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Migration {
    /// The schema was already current.
    None,
    /// A new, empty database was set up.
    Created,
    /// Rows were rewritten; the write-ahead log may hold old values.
    Upgraded,
}

/// Bring the database to the current schema. Each step is one
/// transaction; `seal` encrypts what a step moves out of the clear.
pub(crate) fn migrate(conn: &Connection, seal: &Sealers<'_>) -> Result<Migration, Error> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    match version {
        0 => {
            conn.execute_batch(&format!(
                "BEGIN;
                 {HISTORY_V3}
                 {BOOKMARKS_V4}
                 PRAGMA user_version = {SCHEMA_VERSION};
                 COMMIT;",
            ))?;
            Ok(Migration::Created)
        }
        1 => {
            to_v2(conn)?;
            to_v3(conn, seal.visit)?;
            to_v4(conn, seal.bookmark)?;
            Ok(Migration::Upgraded)
        }
        2 => {
            to_v3(conn, seal.visit)?;
            to_v4(conn, seal.bookmark)?;
            Ok(Migration::Upgraded)
        }
        3 => {
            to_v4(conn, seal.bookmark)?;
            Ok(Migration::Upgraded)
        }
        SCHEMA_VERSION => Ok(Migration::None),
        newer => Err(Error::UnsupportedVersion(newer)),
    }
}

/// Version 2 sealed nothing new: it rounded times to the hour and added a
/// clear visit counter.
fn to_v2(conn: &Connection) -> Result<(), Error> {
    // Number visits in their current order, then drop the minutes
    // and seconds from every stored time.
    conn.execute_batch(&format!(
        "BEGIN;
                 ALTER TABLE history ADD COLUMN seq INTEGER NOT NULL DEFAULT 0;
                 UPDATE history SET seq = ranked.n
                     FROM (SELECT id, ROW_NUMBER() OVER (ORDER BY last_visit, id) AS n
                           FROM history) AS ranked
                     WHERE history.id = ranked.id;
                 UPDATE history SET last_visit = last_visit - last_visit % {p};
                 UPDATE bookmarks SET created = created - created % {p};
                 CREATE INDEX history_by_seq ON history(seq);
                 CREATE TABLE IF NOT EXISTS {PENDING} (x INTEGER);
                 PRAGMA user_version = 2;
                 COMMIT;",
        p = VISIT_TIME_PRECISION_MS
    ))?;
    Ok(())
}

/// Version 3 seals visit counts and the visit order, and drops the row id
/// that kept first-visit order. The old rows are rebuilt into a new table;
/// [`finish_upgrade`] then scrubs the old values from the file.
fn to_v3(conn: &Connection, seal: SealVisit<'_>) -> Result<(), Error> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("ALTER TABLE history RENAME TO history_v2; DROP INDEX IF EXISTS history_by_time; DROP INDEX IF EXISTS history_by_seq;")?;
    tx.execute_batch(HISTORY_V3)?;
    {
        let mut read =
            tx.prepare("SELECT url_key, url, title, visits, last_visit, seq FROM history_v2")?;
        let mut write = tx.prepare(
            "INSERT INTO history (url_key, url, title, meta, last_visit)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            let key: Vec<u8> = r.get(0)?;
            let url: Vec<u8> = r.get(1)?;
            let title: Option<Vec<u8>> = r.get(2)?;
            let visits = u32::try_from(r.get::<_, i64>(3)?.max(0)).unwrap_or(u32::MAX);
            let last: i64 = r.get(4)?;
            let seq = u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0);
            let meta = seal(&key, visits, seq)?;
            write.execute(rusqlite::params![key, url, title, meta, last])?;
        }
    }
    tx.execute_batch(&format!(
        "DROP TABLE history_v2;
         CREATE TABLE IF NOT EXISTS {PENDING} (x INTEGER);
         PRAGMA user_version = 3;"
    ))?;
    tx.commit()?;
    Ok(())
}

/// Version 4 seals when each bookmark was added and the bookmark order,
/// drops the bookmark row id, and adds folders. Bookmarks keep their
/// order and land at the top level.
fn to_v4(conn: &Connection, seal: SealBookmark<'_>) -> Result<(), Error> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("ALTER TABLE bookmarks RENAME TO bookmarks_v3;")?;
    tx.execute_batch(BOOKMARKS_V4)?;
    {
        let mut read = tx.prepare(
            "SELECT url_key, url, title, created FROM bookmarks_v3 ORDER BY created, id",
        )?;
        let mut write = tx
            .prepare("INSERT INTO bookmarks (url_key, url, title, meta) VALUES (?1, ?2, ?3, ?4)")?;
        let mut rows = read.query([])?;
        let mut seq = 0u64;
        while let Some(r) = rows.next()? {
            let key: Vec<u8> = r.get(0)?;
            let url: Vec<u8> = r.get(1)?;
            let title: Option<Vec<u8>> = r.get(2)?;
            let created = u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0);
            seq += 1;
            let meta = seal(&key, coarse(created), seq)?;
            write.execute(rusqlite::params![key, url, title, meta])?;
        }
    }
    tx.execute_batch(&format!(
        "DROP TABLE bookmarks_v3;
         CREATE TABLE IF NOT EXISTS {PENDING} (x INTEGER);
         PRAGMA user_version = 4;"
    ))?;
    tx.commit()?;
    Ok(())
}

/// After an upgrade rewrote rows, rebuild the file so the old values are
/// gone from free pages, the write-ahead log and slack space (rewriting a
/// row can leave its old bytes behind even with `secure_delete`). A no-op
/// when no cleanup is pending. `scrub` truncates the log.
pub(crate) fn finish_upgrade(
    conn: &Connection,
    scrub: impl Fn() -> Result<(), Error>,
) -> Result<(), Error> {
    let pending: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [PENDING],
        |r| r.get(0),
    )?;
    if !pending {
        return Ok(());
    }
    conn.execute_batch("VACUUM")?;
    scrub()?;
    conn.execute_batch(&format!("DROP TABLE {PENDING}"))?;
    scrub()
}

/// `ms` rounded down to the stored precision.
pub(crate) fn coarse(ms: u64) -> u64 {
    ms - ms % VISIT_TIME_PRECISION_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test sealers: `visit` as given, bookmarks as `seq` in big-endian.
    fn sealers<'a>(visit: SealVisit<'a>) -> Sealers<'a> {
        Sealers {
            visit,
            bookmark: &|_, _, seq| Ok(seq.to_be_bytes().to_vec()),
        }
    }

    #[test]
    fn a_version_3_database_seals_bookmark_times_and_order() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!(
            "{HISTORY_V3}
             CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
             INSERT INTO bookmarks (url_key, url, created) VALUES
                 (x'01', x'00', 7200000), (x'02', x'00', 3600000), (x'03', x'00', 7200000);
             PRAGMA user_version = 3;"
        ))
        .unwrap();
        let seen = std::cell::RefCell::new(Vec::new());
        let bookmark = |key: &[u8], created: u64, seq: u64| {
            seen.borrow_mut().push((key.to_vec(), created, seq));
            Ok(seq.to_be_bytes().to_vec())
        };
        let visit = |_: &[u8], _: u32, _: u64| Ok(vec![]);
        let s = Sealers {
            visit: &visit,
            bookmark: &bookmark,
        };
        assert_eq!(migrate(&conn, &s).unwrap(), Migration::Upgraded);
        assert_eq!(
            *seen.borrow(),
            [
                (vec![2], 3_600_000, 1),
                (vec![1], 7_200_000, 2),
                (vec![3], 7_200_000, 3)
            ],
            "order kept: by time, then by the old row id"
        );
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('bookmarks')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(columns, ["url_key", "url", "title", "meta"]);
        let rowid: Result<i64, _> = conn.query_row("SELECT rowid FROM bookmarks", [], |r| r.get(0));
        assert!(rowid.is_err(), "bookmarks must have no row id");
        assert_eq!(migrate(&conn, &s).unwrap(), Migration::None);
    }

    #[test]
    fn times_are_rounded_down_to_the_hour() {
        assert_eq!(coarse(0), 0);
        assert_eq!(coarse(VISIT_TIME_PRECISION_MS - 1), 0);
        assert_eq!(
            coarse(3 * VISIT_TIME_PRECISION_MS + 59_000),
            3 * VISIT_TIME_PRECISION_MS
        );
    }

    #[test]
    fn a_failed_seal_leaves_a_version_2_file_as_it_was() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE history (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, visits INTEGER NOT NULL,
                 last_visit INTEGER NOT NULL, seq INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX history_by_time ON history(last_visit);
             CREATE INDEX history_by_seq ON history(seq);
             CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
             INSERT INTO history (url_key, url, visits, last_visit, seq) VALUES
                 (x'01', x'00', 3, 0, 1), (x'02', x'00', 5, 0, 2), (x'03', x'00', 9, 0, 3);
             PRAGMA user_version = 2;",
        )
        .unwrap();
        let calls = std::cell::Cell::new(0);
        let failing = |_: &[u8], _: u32, _: u64| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                Err(Error::Corrupt)
            } else {
                Ok(vec![0])
            }
        };
        assert!(migrate(&conn, &sealers(&failing)).is_err());
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
        let visits: Vec<i64> = conn
            .prepare("SELECT visits FROM history ORDER BY seq")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(visits, [3, 5, 9], "the old table is intact");
        let seal = |_: &[u8], visits: u32, _: u64| Ok(visits.to_be_bytes().to_vec());
        assert_eq!(
            migrate(&conn, &sealers(&seal)).unwrap(),
            Migration::Upgraded
        );
        let sealed: Vec<Vec<u8>> = conn
            .prepare("SELECT meta FROM history ORDER BY url_key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            sealed,
            [vec![0, 0, 0, 3], vec![0, 0, 0, 5], vec![0, 0, 0, 9]]
        );
    }

    #[test]
    fn a_version_1_database_keeps_its_order_and_loses_its_minutes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE history (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, visits INTEGER NOT NULL,
                 last_visit INTEGER NOT NULL);
             CREATE INDEX history_by_time ON history(last_visit);
             CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
             INSERT INTO history (url_key, url, visits, last_visit) VALUES
                 (x'01', x'00', 1, 7200123), (x'02', x'00', 1, 3600999), (x'03', x'00', 1, 7200500);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        // A stand-in for sealing that keeps the order visible to the test.
        let seal = |_: &[u8], visits: u32, seq: u64| {
            assert_eq!(visits, 1);
            Ok(seq.to_be_bytes().to_vec())
        };
        assert_eq!(
            migrate(&conn, &sealers(&seal)).unwrap(),
            Migration::Upgraded
        );
        let rows: Vec<(Vec<u8>, i64)> = conn
            .prepare("SELECT url_key, last_visit FROM history ORDER BY meta DESC")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (vec![3], 7_200_000),
                (vec![1], 7_200_000),
                (vec![2], 3_600_000)
            ]
        );
        assert_eq!(migrate(&conn, &sealers(&seal)).unwrap(), Migration::None);
        // No clear count, order or row id is left.
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('history')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(columns, ["url_key", "url", "title", "meta", "last_visit"]);
        let rowid: Result<i64, _> = conn.query_row("SELECT rowid FROM history", [], |r| r.get(0));
        assert!(rowid.is_err(), "history must have no row id");
    }
}
