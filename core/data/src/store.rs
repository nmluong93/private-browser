use std::path::{Path, PathBuf};
use std::sync::Arc;

use pb_ports::{PlatformPort, SecureStore};
use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::{INDEX_LEN, KEY_NAME, Keys};
use crate::schema::{self, coarse};
use crate::suggest::{Key, SuggestIndex};
use crate::visits::{self, Meta, VisitOrder};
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

/// Encrypted history and bookmarks in one SQLite file.
///
/// URLs, titles, visit counts and visit order are encrypted per field
/// (ADR 0006, ADR 0016); the values in the file are only ciphertext,
/// keyed URL hashes and times rounded to the hour. Where SQLite places
/// new rows, and its write-ahead log, still follow write order until
/// [`compact`](Self::compact) rewrites the file.
///
/// Every method does disk I/O: shells call the store from a background
/// thread, never the UI thread. Private tabs never reach it: the core only
/// reports normal tabs.
pub struct DataStore {
    pub(crate) conn: Connection,
    /// The database file; `None` in memory.
    pub(crate) path: Option<PathBuf>,
    pub(crate) keys: Keys,
    pub(crate) platform: Arc<dyn PlatformPort>,
    /// Built on first use; see [`warm_up`](Self::warm_up).
    pub(crate) index: Option<SuggestIndex>,
    /// The visit order, once read (it is sealed in the file, so reading
    /// it opens every row once). Loaded by `warm_up` and the first write.
    order: Option<VisitOrder>,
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
        schema::finish_upgrade(&store.conn, || store.scrub_wal())?;
        Ok(store)
    }

    /// A store that lives only in memory, for tests.
    pub fn open_in_memory(
        secrets: &dyn SecureStore,
        platform: Arc<dyn PlatformPort>,
    ) -> Result<Self, Error> {
        let store = Self::init(Connection::open_in_memory()?, secrets, platform)?;
        schema::finish_upgrade(&store.conn, || Ok(()))?;
        Ok(store)
    }

    fn init(
        conn: Connection,
        secrets: &dyn SecureStore,
        platform: Arc<dyn PlatformPort>,
    ) -> Result<Self, Error> {
        // Deleted rows are overwritten, so "clear history" leaves nothing
        // to recover from the file.
        conn.pragma_update(None, "secure_delete", "ON")?;
        let keys = Keys::load_or_create(secrets, platform.as_ref())?;
        let seal = |key: &[u8], visits: u32, seq: u64| {
            visits::seal_meta(&keys, platform.as_ref(), key, Meta { visits, seq })
        };
        schema::migrate(&conn, &seal)?;
        Ok(Self {
            conn,
            path: None,
            keys,
            platform,
            index: None,
            order: None,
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
        self.load_order()?;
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
        let now = coarse(self.platform.now_unix_ms());
        self.load_order()?;
        let mut order = self.order.take().unwrap_or_default();
        let mut seq = order.last_seq();
        // Places given out in this transaction; applied to the order only
        // once it commits.
        let mut placed: Vec<(Vec<u8>, u64)> = Vec::with_capacity(updates.len());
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
                seq += 1;
                let prior: Option<Vec<u8>> = tx
                    .prepare_cached("SELECT meta FROM history WHERE url_key = ?1")?
                    .query_row(params![&key[..]], |r| r.get(0))
                    .optional()?;
                let visits = prior
                    .and_then(|m| visits::open_meta(&self.keys, &key, &m))
                    .map_or(0, |m| m.visits)
                    .saturating_add(1);
                let meta = visits::seal_meta(
                    &self.keys,
                    self.platform.as_ref(),
                    &key,
                    Meta { visits, seq },
                )?;
                tx.execute(
                    "INSERT INTO history (url_key, url, title, meta, last_visit)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(url_key) DO UPDATE SET
                         meta = excluded.meta,
                         last_visit = excluded.last_visit,
                         title = COALESCE(excluded.title, title)",
                    params![&key[..], url, title, meta, now_i64(now)],
                )?;
                placed.push((key.to_vec(), seq));
            } else if let Some(title) = title {
                tx.execute(
                    "UPDATE history SET title = ?1 WHERE url_key = ?2",
                    params![title, &key[..]],
                )?;
            }
        }
        // Keep history bounded: drop the least recently visited pages.
        for (key, seq) in placed {
            order.set(key, seq);
        }
        let evicted = order.beyond(MAX_HISTORY);
        for key in &evicted {
            tx.execute("DELETE FROM history WHERE url_key = ?1", params![key])?;
        }
        tx.commit()?;
        for key in &evicted {
            order.remove(key);
        }
        self.order = Some(order);
        if self.index.is_some() {
            // Update only what changed: the touched pages and the evicted ones.
            for u in updates {
                let key = self.keys.index(&u.url)?;
                let row = self.history_row(&key)?;
                if let (Some(index), Some(e)) = (self.index.as_mut(), row) {
                    index.upsert(key, &e.url, e.title.as_deref(), e.visits, e.last_visit_ms);
                }
            }
            self.unindex_history(&evicted);
        }
        Ok(())
    }

    /// History, most recent first, `limit` entries after `offset`. The
    /// first call before [`warm_up`](Self::warm_up) or a write reads the
    /// visit order once (about 26 ms with full history); later pages
    /// reuse it.
    pub fn history(&mut self, limit: usize, offset: usize) -> Result<Vec<HistoryEntry>, Error> {
        self.load_order()?;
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
        if let Some(order) = self.order.as_mut() {
            order.remove(&key);
        }
        self.scrub_wal()
    }

    /// Forget all history (Burn). Bookmarks stay.
    pub fn clear_history(&mut self) -> Result<(), Error> {
        self.conn.execute("DELETE FROM history", [])?;
        if let Some(index) = self.index.as_mut() {
            index.clear_history();
        }
        if self.order.is_some() {
            self.order = Some(VisitOrder::default());
        }
        self.scrub_wal()
    }

    /// Rewrite the file in key order and truncate its log, so where rows
    /// sit in the file and which log frames changed say nothing about
    /// when pages were visited (ADR 0016). New rows are placed in write
    /// order until the next compaction. Rewrites the whole file: shells
    /// call it once a day on the store's background queue (at launch when
    /// a day has passed, and from the daily background-task scheduler
    /// while the app stays open), never on the UI thread.
    pub fn compact(&mut self) -> Result<(), Error> {
        self.conn.execute_batch("VACUUM")?;
        self.scrub_wal()
    }

    /// Read the visit order from the file, once.
    fn load_order(&mut self) -> Result<(), Error> {
        if self.order.is_none() {
            self.order = Some(VisitOrder::load(&self.conn, &self.keys)?);
        }
        Ok(())
    }

    /// Drop the given pages from the suggestions index and the visit
    /// order (they are already gone from the file).
    pub(crate) fn unindex_history(&mut self, keys: &[Vec<u8>]) {
        if let Some(order) = self.order.as_mut() {
            for key in keys {
                order.remove(key);
            }
        }
        if let Some(index) = self.index.as_mut() {
            for key in keys {
                if let Ok(key) = <Key>::try_from(key.as_slice()) {
                    index.remove_history(&key);
                }
            }
        }
    }

    /// `secure_delete` overwrites freed pages in the database file, but the
    /// write-ahead log still holds the old pages until a checkpoint. Copy
    /// the log into the file and truncate it, so deleted rows survive
    /// nowhere. Fails if a reader kept the log busy.
    pub(crate) fn scrub_wal(&self) -> Result<(), Error> {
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
            params![
                &key[..],
                sealed_url,
                sealed_title,
                now_i64(coarse(p.now_unix_ms()))
            ],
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
        self.sealed_history_row(key)?
            .map(|(url, title, meta, last)| self.decrypt_history(key, &url, title, &meta, last))
            .transpose()
    }

    /// A row's columns as stored: url, title, meta, last visit.
    #[allow(clippy::type_complexity)]
    fn sealed_history_row(
        &self,
        key: &Key,
    ) -> Result<Option<(Vec<u8>, Option<Vec<u8>>, Vec<u8>, i64)>, Error> {
        Ok(self
            .conn
            .prepare_cached("SELECT url, title, meta, last_visit FROM history WHERE url_key = ?1")?
            .query_row(params![&key[..]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?)
    }

    /// Rows that fail to decrypt are skipped: they cannot be shown, and one
    /// damaged row must not hide the rest.
    fn history_rows(&self, limit: usize, offset: usize) -> Result<Vec<(Key, HistoryEntry)>, Error> {
        // Callers load the order first; an empty one lists nothing.
        let empty = VisitOrder::default();
        let order = self.order.as_ref().unwrap_or(&empty);
        let mut out = Vec::with_capacity(limit.min(order.len().saturating_sub(offset)));
        for key in order.newest(offset, limit) {
            let Ok(key) = <Key>::try_from(key) else {
                continue;
            };
            let Some((url, title, meta, last)) = self.sealed_history_row(&key)? else {
                continue;
            };
            if let Ok(e) = self.decrypt_history(&key, &url, title, &meta, last) {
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
        meta: &[u8],
        last: i64,
    ) -> Result<HistoryEntry, Error> {
        let meta = visits::open_meta(&self.keys, key, meta).ok_or(Error::Corrupt)?;
        Ok(HistoryEntry {
            url: self.keys.open_string(url, &ctx(b"hu", key))?,
            title: title
                .map(|t| self.keys.open_string(&t, &ctx(b"ht", key)))
                .transpose()?,
            visits: meta.visits,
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

pub(crate) fn now_i64(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}
