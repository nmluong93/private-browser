use std::path::{Path, PathBuf};
use std::sync::Arc;

use pb_ports::{PlatformPort, SecureStore};
use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::{INDEX_LEN, KEY_NAME, Keys};
use crate::suggest::{Key, SuggestIndex};
use crate::{Bookmark, Error, HistoryEntry, HistoryUpdate, Suggestion};

/// Most pages kept in history; the least recently visited go first.
pub const MAX_HISTORY: usize = 10_000;
/// Most bookmarks.
pub const MAX_BOOKMARKS: usize = 10_000;
/// Longest URL stored, in bytes. Longer pages are left out of history
/// (and refused as bookmarks), which bounds the file and the suggestions
/// index to tens of MB even when full.
pub const MAX_URL_BYTES: usize = 4 * 1024;
/// Longest title stored, in bytes.
pub const MAX_TITLE_BYTES: usize = 1024;

const SCHEMA_VERSION: i64 = 1;

/// Encrypted history and bookmarks in one SQLite file.
///
/// URLs and titles are encrypted per field (ADR 0006); the file holds only
/// ciphertext, keyed URL hashes, counts and times. Every method does disk
/// I/O: shells call the store from a background thread, never the UI thread.
/// Private tabs never reach it: the core only reports normal tabs.
pub struct DataStore {
    conn: Connection,
    /// The database file; `None` in memory.
    path: Option<PathBuf>,
    keys: Keys,
    platform: Arc<dyn PlatformPort>,
    /// Built on first use; see [`warm_up`](Self::warm_up).
    index: Option<SuggestIndex>,
}

impl DataStore {
    /// Open or create the store at `path`. The encryption key comes from
    /// `secrets`, created there on first use.
    pub fn open(
        path: &Path,
        secrets: &dyn SecureStore,
        platform: Arc<dyn PlatformPort>,
    ) -> Result<Self, Error> {
        let conn = Connection::open(path)?;
        // WAL: readers never wait on the writer, fewer fsyncs per write.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let mut store = Self::init(conn, secrets, platform)?;
        store.path = Some(path.to_owned());
        Ok(store)
    }

    /// A store that lives only in memory, for tests.
    pub fn open_in_memory(
        secrets: &dyn SecureStore,
        platform: Arc<dyn PlatformPort>,
    ) -> Result<Self, Error> {
        Self::init(Connection::open_in_memory()?, secrets, platform)
    }

    fn init(
        conn: Connection,
        secrets: &dyn SecureStore,
        platform: Arc<dyn PlatformPort>,
    ) -> Result<Self, Error> {
        // Deleted rows are overwritten, so "clear history" leaves nothing
        // to recover from the file.
        conn.pragma_update(None, "secure_delete", "ON")?;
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
                         last_visit INTEGER NOT NULL
                     );
                     CREATE INDEX history_by_time ON history(last_visit);
                     CREATE TABLE bookmarks (
                         id INTEGER PRIMARY KEY,
                         url_key BLOB NOT NULL UNIQUE,
                         url BLOB NOT NULL,
                         title BLOB,
                         created INTEGER NOT NULL
                     );
                     PRAGMA user_version = 1;
                     COMMIT;",
                )?;
            }
            SCHEMA_VERSION => {}
            newer => return Err(Error::UnsupportedVersion(newer)),
        }
        let keys = Keys::load_or_create(secrets, platform.as_ref())?;
        Ok(Self {
            conn,
            path: None,
            keys,
            platform,
            index: None,
        })
    }

    /// Delete everything this store holds, for "Erase all data": the key in
    /// the secure store first (so any copy of the file left anywhere is
    /// unreadable), then the database files. Burn only clears history; this
    /// also removes bookmarks.
    pub fn erase(self, secrets: &dyn SecureStore) -> Result<(), Error> {
        let Self { conn, path, .. } = self;
        conn.close().map_err(|(_, e)| Error::from(e))?;
        match path {
            Some(path) => Self::erase_at(&path, secrets),
            None => Ok(secrets.delete(KEY_NAME)?),
        }
    }

    /// [`erase`](Self::erase) for a store that is not open, e.g. to retry
    /// an erase that failed part way. Succeeds when nothing is left.
    pub fn erase_at(path: &Path, secrets: &dyn SecureStore) -> Result<(), Error> {
        secrets.delete(KEY_NAME)?;
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Error::Io),
            }
        }
        Ok(())
    }

    /// Whether the suggestions index is built, so
    /// [`suggest`](Self::suggest) does no I/O.
    pub fn is_warm(&self) -> bool {
        self.index.is_some()
    }

    /// Build the suggestions index now (decrypts every row). Shells call it
    /// once in the background after launch so the first keystroke is fast.
    pub fn warm_up(&mut self) -> Result<(), Error> {
        if self.index.is_some() {
            return Ok(());
        }
        let mut index = SuggestIndex::default();
        for e in self.history_rows(MAX_HISTORY, 0)? {
            index.upsert(
                e.0,
                &e.1.url,
                e.1.title.as_deref(),
                e.1.visits,
                e.1.last_visit_ms,
            );
        }
        for (key, b) in self.bookmark_rows()? {
            index.set_bookmarked(key, &b.url, b.title.as_deref(), true);
        }
        self.index = Some(index);
        Ok(())
    }

    /// Record page loads and late titles from the core, in one transaction.
    /// Updates with a URL over [`MAX_URL_BYTES`] or a title over
    /// [`MAX_TITLE_BYTES`] are skipped, so one odd page cannot lose the rest.
    pub fn record(&mut self, updates: &[HistoryUpdate]) -> Result<(), Error> {
        let updates: Vec<&HistoryUpdate> = updates
            .iter()
            .filter(|u| check(&u.url, u.title.as_deref()).is_ok())
            .collect();
        let now = self.platform.now_unix_ms();
        let tx = self.conn.transaction()?;
        for &u in &updates {
            let key = self.keys.index(&u.url)?;
            let title = u
                .title
                .as_deref()
                .map(|t| {
                    self.keys
                        .seal(self.platform.as_ref(), t.as_bytes(), &ctx(b"ht", &key))
                })
                .transpose()?;
            if u.new_visit {
                let url =
                    self.keys
                        .seal(self.platform.as_ref(), u.url.as_bytes(), &ctx(b"hu", &key))?;
                tx.execute(
                    "INSERT INTO history (url_key, url, title, visits, last_visit)
                     VALUES (?1, ?2, ?3, 1, ?4)
                     ON CONFLICT(url_key) DO UPDATE SET
                         visits = visits + 1,
                         last_visit = excluded.last_visit,
                         title = COALESCE(excluded.title, title)",
                    params![&key[..], url, title, now_i64(now)],
                )?;
            } else if let Some(title) = title {
                tx.execute(
                    "UPDATE history SET title = ?1 WHERE url_key = ?2",
                    params![title, &key[..]],
                )?;
            }
        }
        // Keep history bounded: drop the least recently visited pages.
        let evicted: Vec<Vec<u8>> = {
            let mut stmt = tx.prepare_cached(
                "SELECT url_key FROM history ORDER BY last_visit DESC, id DESC
                 LIMIT -1 OFFSET ?1",
            )?;
            let rows = stmt.query_map(params![MAX_HISTORY as i64], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for key in &evicted {
            tx.execute("DELETE FROM history WHERE url_key = ?1", params![key])?;
        }
        tx.commit()?;
        if self.index.is_some() {
            // Update only what changed: the touched pages and the evicted ones.
            for u in updates {
                let key = self.keys.index(&u.url)?;
                let row = self.history_row(&key)?;
                if let (Some(index), Some(e)) = (self.index.as_mut(), row) {
                    index.upsert(key, &e.url, e.title.as_deref(), e.visits, e.last_visit_ms);
                }
            }
            if let Some(index) = self.index.as_mut() {
                for key in evicted {
                    if let Ok(key) = <Key>::try_from(key.as_slice()) {
                        index.remove_history(&key);
                    }
                }
            }
        }
        Ok(())
    }

    /// History, most recent first, `limit` entries after `offset`.
    pub fn history(&self, limit: usize, offset: usize) -> Result<Vec<HistoryEntry>, Error> {
        Ok(self
            .history_rows(limit, offset)?
            .into_iter()
            .map(|(_, e)| e)
            .collect())
    }

    /// Number of pages in history.
    pub fn history_len(&self) -> Result<usize, Error> {
        count(&self.conn, "SELECT COUNT(*) FROM history")
    }

    /// Forget one page.
    pub fn delete_history(&mut self, url: &str) -> Result<(), Error> {
        let key = self.keys.index(url)?;
        self.conn
            .execute("DELETE FROM history WHERE url_key = ?1", params![&key[..]])?;
        if let Some(index) = self.index.as_mut() {
            index.remove_history(&key);
        }
        self.scrub_wal()
    }

    /// Forget all history (Burn). Bookmarks stay.
    pub fn clear_history(&mut self) -> Result<(), Error> {
        self.conn.execute("DELETE FROM history", [])?;
        if let Some(index) = self.index.as_mut() {
            index.clear_history();
        }
        self.scrub_wal()
    }

    /// `secure_delete` overwrites freed pages in the database file, but the
    /// write-ahead log still holds the old pages until a checkpoint. Copy
    /// the log into the file and truncate it, so deleted rows survive
    /// nowhere. Fails if a reader kept the log busy.
    fn scrub_wal(&self) -> Result<(), Error> {
        if self.path.is_none() {
            return Ok(());
        }
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(Error::Storage(rusqlite::ffi::SQLITE_BUSY));
        }
        Ok(())
    }

    /// Bookmark a page, or update its title if already bookmarked.
    pub fn add_bookmark(&mut self, url: &str, title: Option<&str>) -> Result<(), Error> {
        check(url, title)?;
        let key = self.keys.index(url)?;
        let exists = self.is_bookmarked_key(&key)?;
        if !exists && count(&self.conn, "SELECT COUNT(*) FROM bookmarks")? >= MAX_BOOKMARKS {
            return Err(Error::TooManyBookmarks);
        }
        let p = self.platform.as_ref();
        let sealed_url = self.keys.seal(p, url.as_bytes(), &ctx(b"bu", &key))?;
        let sealed_title = title
            .map(|t| self.keys.seal(p, t.as_bytes(), &ctx(b"bt", &key)))
            .transpose()?;
        self.conn.execute(
            "INSERT INTO bookmarks (url_key, url, title, created) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(url_key) DO UPDATE SET title = excluded.title",
            params![&key[..], sealed_url, sealed_title, now_i64(p.now_unix_ms())],
        )?;
        if let Some(index) = self.index.as_mut() {
            index.set_bookmarked(key, url, title, true);
        }
        Ok(())
    }

    /// Remove a bookmark. Returns whether it existed.
    pub fn remove_bookmark(&mut self, url: &str) -> Result<bool, Error> {
        let key = self.keys.index(url)?;
        let n = self.conn.execute(
            "DELETE FROM bookmarks WHERE url_key = ?1",
            params![&key[..]],
        )?;
        if let Some(index) = self.index.as_mut() {
            index.set_bookmarked(key, url, None, false);
        }
        Ok(n > 0)
    }

    /// Whether `url` is bookmarked (for the star in the address bar).
    pub fn is_bookmarked(&self, url: &str) -> Result<bool, Error> {
        self.is_bookmarked_key(&self.keys.index(url)?)
    }

    /// All bookmarks, newest first.
    pub fn bookmarks(&self) -> Result<Vec<Bookmark>, Error> {
        Ok(self.bookmark_rows()?.into_iter().map(|(_, b)| b).collect())
    }

    /// Address-bar suggestions for `input`, best first. Builds the index on
    /// first use if [`warm_up`](Self::warm_up) has not run.
    pub fn suggest(&mut self, input: &str, limit: usize) -> Result<Vec<Suggestion>, Error> {
        self.warm_up()?;
        let now = self.platform.now_unix_ms();
        Ok(self
            .index
            .as_ref()
            .map(|i| i.search(input, limit, now))
            .unwrap_or_default())
    }

    fn is_bookmarked_key(&self, key: &Key) -> Result<bool, Error> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM bookmarks WHERE url_key = ?1",
                params![&key[..]],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    fn history_row(&self, key: &Key) -> Result<Option<HistoryEntry>, Error> {
        let row = self
            .conn
            .query_row(
                "SELECT url, title, visits, last_visit FROM history WHERE url_key = ?1",
                params![&key[..]],
                |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        row.map(|(url, title, visits, last)| self.decrypt_history(key, &url, title, visits, last))
            .transpose()
    }

    /// Rows that fail to decrypt are skipped: they cannot be shown, and one
    /// damaged row must not hide the rest.
    fn history_rows(&self, limit: usize, offset: usize) -> Result<Vec<(Key, HistoryEntry)>, Error> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT url_key, url, title, visits, last_visit FROM history
             ORDER BY last_visit DESC, id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![limit as i64, offset as i64], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::with_capacity(limit.min(1024));
        for row in rows {
            let (key, url, title, visits, last) = row?;
            let Ok(key) = <Key>::try_from(key.as_slice()) else {
                continue;
            };
            if let Ok(e) = self.decrypt_history(&key, &url, title, visits, last) {
                out.push((key, e));
            }
        }
        Ok(out)
    }

    fn decrypt_history(
        &self,
        key: &Key,
        url: &[u8],
        title: Option<Vec<u8>>,
        visits: i64,
        last: i64,
    ) -> Result<HistoryEntry, Error> {
        Ok(HistoryEntry {
            url: self.keys.open_string(url, &ctx(b"hu", key))?,
            title: title
                .map(|t| self.keys.open_string(&t, &ctx(b"ht", key)))
                .transpose()?,
            visits: u32::try_from(visits).unwrap_or(u32::MAX),
            last_visit_ms: u64::try_from(last).unwrap_or(0),
        })
    }

    fn bookmark_rows(&self) -> Result<Vec<(Key, Bookmark)>, Error> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT url_key, url, title, created FROM bookmarks ORDER BY created DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (key, url, title, created) = row?;
            let Ok(key) = <Key>::try_from(key.as_slice()) else {
                continue;
            };
            let url = self.keys.open_string(&url, &ctx(b"bu", &key));
            let title = title
                .map(|t| self.keys.open_string(&t, &ctx(b"bt", &key)))
                .transpose();
            if let (Ok(url), Ok(title)) = (url, title) {
                out.push((
                    key,
                    Bookmark {
                        url,
                        title,
                        created_ms: u64::try_from(created).unwrap_or(0),
                    },
                ));
            }
        }
        Ok(out)
    }
}

impl std::fmt::Debug for DataStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataStore")
    }
}

/// Associated data binding a ciphertext to its column and row, so values
/// cannot be swapped between rows or columns.
fn ctx(column: &[u8; 2], key: &[u8; INDEX_LEN]) -> [u8; 2 + INDEX_LEN] {
    let mut out = [0u8; 2 + INDEX_LEN];
    out[..2].copy_from_slice(column);
    out[2..].copy_from_slice(key);
    out
}

fn check(url: &str, title: Option<&str>) -> Result<(), Error> {
    if url.len() > MAX_URL_BYTES || title.is_some_and(|t| t.len() > MAX_TITLE_BYTES) {
        return Err(Error::TooLong);
    }
    Ok(())
}

fn count(conn: &Connection, sql: &str) -> Result<usize, Error> {
    let n: i64 = conn.query_row(sql, [], |r| r.get(0))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

fn now_i64(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}
