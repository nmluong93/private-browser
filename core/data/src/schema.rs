//! Database schema and migrations.

use rusqlite::Connection;

use crate::Error;

/// Visit times are stored rounded down to the hour, so the file never
/// says when, to the minute, a page was opened (threat model T8). Order
/// within an hour comes from a visit counter instead.
pub(crate) const VISIT_TIME_PRECISION_MS: u64 = 60 * 60 * 1000;

const SCHEMA_VERSION: i64 = 2;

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

/// Bring the database to the current schema, in one transaction.
pub(crate) fn migrate(conn: &Connection) -> Result<Migration, Error> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    match version {
        0 => {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE history (
                     id INTEGER PRIMARY KEY,
                     url_key BLOB NOT NULL UNIQUE,
                     url BLOB NOT NULL,
                     title BLOB,
                     visits INTEGER NOT NULL,
                     last_visit INTEGER NOT NULL,
                     seq INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE INDEX history_by_time ON history(last_visit);
                 CREATE INDEX history_by_seq ON history(seq);
                 CREATE TABLE bookmarks (
                     id INTEGER PRIMARY KEY,
                     url_key BLOB NOT NULL UNIQUE,
                     url BLOB NOT NULL,
                     title BLOB,
                     created INTEGER NOT NULL
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
            Ok(Migration::Created)
        }
        1 => {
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
                 CREATE TABLE {PENDING} (x INTEGER);
                 PRAGMA user_version = 2;
                 COMMIT;",
                p = VISIT_TIME_PRECISION_MS
            ))?;
            Ok(Migration::Upgraded)
        }
        SCHEMA_VERSION => Ok(Migration::None),
        newer => Err(Error::UnsupportedVersion(newer)),
    }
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
        assert_eq!(migrate(&conn).unwrap(), Migration::Upgraded);
        let rows: Vec<(Vec<u8>, i64)> = conn
            .prepare("SELECT url_key, last_visit FROM history ORDER BY seq DESC")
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
        assert_eq!(migrate(&conn).unwrap(), Migration::None);
    }
}
