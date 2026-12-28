//! Bookmarks (ADR 0018); folders are in `folders.rs`, bookmark files in
//! `bookmark_io.rs`.
//!
//! URLs, titles and folder names are sealed like history (ADR 0006); when
//! a bookmark was added, the bookmark order, each bookmark's folder and
//! each folder's parent are sealed in `meta` ([`crate::marks`]). The tree
//! is read into memory once per store; every write updates the file in
//! one statement or transaction, then the tree.

use rusqlite::{OptionalExtension, params};

use crate::marks::{self, BookmarkMeta, Marks, ROOT, folder_key};
use crate::schema::coarse;
use crate::store::{DataStore, MAX_BOOKMARKS, MAX_TITLE_BYTES, check_bookmark, count, ctx};
use crate::suggest::Key;
use crate::{Bookmark, Error, FolderId};

pub(crate) fn to_id(folder: Option<FolderId>) -> u64 {
    folder.map_or(ROOT, |f| f.0)
}

pub(crate) fn from_id(id: u64) -> Option<FolderId> {
    (id != ROOT).then_some(FolderId(id))
}

pub(crate) fn check_name(name: &str) -> Result<(), Error> {
    if name.len() > MAX_TITLE_BYTES {
        return Err(Error::TooLong);
    }
    Ok(())
}

impl DataStore {
    /// Read the bookmark tree from the file, once.
    pub(crate) fn load_marks(&mut self) -> Result<&mut Marks, Error> {
        if self.marks.is_none() {
            self.marks = Some(Marks::load(&self.conn, &self.keys)?);
        }
        self.marks.as_mut().ok_or(Error::Corrupt)
    }

    pub(crate) fn seal_meta(&self, key: &Key, meta: BookmarkMeta) -> Result<Vec<u8>, Error> {
        marks::seal_bookmark(&self.keys, self.platform.as_ref(), key, meta)
    }

    pub(crate) fn seal_url_title(
        &self,
        key: &Key,
        url: &str,
        title: Option<&str>,
    ) -> Result<(Vec<u8>, Option<Vec<u8>>), Error> {
        let p = self.platform.as_ref();
        let url = self.keys.seal(p, url.as_bytes(), &ctx(b"bu", key))?;
        let title = title
            .map(|t| self.keys.seal(p, t.as_bytes(), &ctx(b"bt", key)))
            .transpose()?;
        Ok((url, title))
    }

    pub(crate) fn seal_name(&self, id: u64, name: &str) -> Result<Vec<u8>, Error> {
        self.keys.seal(
            self.platform.as_ref(),
            name.as_bytes(),
            &marks::context(b"fn", &folder_key(id)),
        )
    }

    /// Bookmark a page at the top level, or update its title if already
    /// bookmarked (it stays in its folder).
    pub fn add_bookmark(&mut self, url: &str, title: Option<&str>) -> Result<(), Error> {
        self.add_bookmark_in(url, title, None)
    }

    /// Bookmark a page in `folder`, or update its title if already
    /// bookmarked (it stays where it is; see
    /// [`move_bookmark`](Self::move_bookmark)).
    pub fn add_bookmark_in(
        &mut self,
        url: &str,
        title: Option<&str>,
        folder: Option<FolderId>,
    ) -> Result<(), Error> {
        check_bookmark(url, title)?;
        let key = self.keys.index(url)?;
        let (url_blob, title_blob) = self.seal_url_title(&key, url, title)?;
        let now = coarse(self.platform.now_unix_ms());
        let marks = self.load_marks()?;
        if marks.get(&key).is_some() {
            self.conn.execute(
                "UPDATE bookmarks SET title = ?1 WHERE url_key = ?2",
                params![title_blob, &key[..]],
            )?;
        } else {
            if marks.len() >= MAX_BOOKMARKS {
                return Err(Error::TooManyBookmarks);
            }
            let folder = to_id(folder);
            if !marks.has_folder(folder) {
                return Err(Error::UnknownFolder);
            }
            let meta = BookmarkMeta {
                created_ms: now,
                seq: marks.next_seq(),
                folder,
            };
            let meta_blob = self.seal_meta(&key, meta)?;
            self.conn.execute(
                "INSERT INTO bookmarks (url_key, url, title, meta) VALUES (?1, ?2, ?3, ?4)",
                params![&key[..], url_blob, title_blob, meta_blob],
            )?;
            self.load_marks()?.insert(key, meta);
        }
        if let Some(index) = self.index.as_mut() {
            index.set_bookmarked(key, url, title, true);
        }
        Ok(())
    }

    /// Change a bookmark's URL and title, keeping its folder, time and
    /// place. Returns `false` if `url` is not bookmarked.
    pub fn update_bookmark(
        &mut self,
        url: &str,
        new_url: &str,
        title: Option<&str>,
    ) -> Result<bool, Error> {
        check_bookmark(new_url, title)?;
        let key = self.keys.index(url)?;
        let new_key = self.keys.index(new_url)?;
        let marks = self.load_marks()?;
        let Some(meta) = marks.get(&key) else {
            return Ok(false);
        };
        if new_key != key && marks.get(&new_key).is_some() {
            return Err(Error::AlreadyBookmarked);
        }
        let (url_blob, title_blob) = self.seal_url_title(&new_key, new_url, title)?;
        let meta_blob = self.seal_meta(&new_key, meta)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM bookmarks WHERE url_key = ?1",
            params![&key[..]],
        )?;
        tx.execute(
            "INSERT INTO bookmarks (url_key, url, title, meta) VALUES (?1, ?2, ?3, ?4)",
            params![&new_key[..], url_blob, title_blob, meta_blob],
        )?;
        tx.commit()?;
        let marks = self.load_marks()?;
        marks.remove(&key);
        marks.insert(new_key, meta);
        if let Some(index) = self.index.as_mut() {
            index.set_bookmarked(key, url, None, false);
            index.set_bookmarked(new_key, new_url, title, true);
        }
        Ok(true)
    }

    /// Move a bookmark to `folder` (`None`: the top level). Returns `false`
    /// if `url` is not bookmarked.
    pub fn move_bookmark(&mut self, url: &str, folder: Option<FolderId>) -> Result<bool, Error> {
        let key = self.keys.index(url)?;
        let folder = to_id(folder);
        let marks = self.load_marks()?;
        if !marks.has_folder(folder) {
            return Err(Error::UnknownFolder);
        }
        let Some(mut meta) = marks.get(&key) else {
            return Ok(false);
        };
        meta.folder = folder;
        let blob = self.seal_meta(&key, meta)?;
        self.conn.execute(
            "UPDATE bookmarks SET meta = ?1 WHERE url_key = ?2",
            params![blob, &key[..]],
        )?;
        self.load_marks()?.insert(key, meta);
        Ok(true)
    }

    /// Remove a bookmark. Returns whether it existed.
    pub fn remove_bookmark(&mut self, url: &str) -> Result<bool, Error> {
        let key = self.keys.index(url)?;
        let n = self.conn.execute(
            "DELETE FROM bookmarks WHERE url_key = ?1",
            params![&key[..]],
        )?;
        if let Some(marks) = self.marks.as_mut() {
            marks.remove(&key);
        }
        if let Some(index) = self.index.as_mut() {
            index.set_bookmarked(key, url, None, false);
        }
        Ok(n > 0)
    }

    /// Whether `url` is bookmarked (for the star in the address bar).
    pub fn is_bookmarked(&self, url: &str) -> Result<bool, Error> {
        let key = self.keys.index(url)?;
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

    /// Number of bookmarks, in all folders.
    pub fn bookmark_count(&self) -> Result<usize, Error> {
        count(&self.conn, "SELECT COUNT(*) FROM bookmarks")
    }

    /// All bookmarks in every folder, newest first. Decrypts every row:
    /// for a folder view use [`bookmarks_in`](Self::bookmarks_in).
    pub fn bookmarks(&mut self) -> Result<Vec<Bookmark>, Error> {
        Ok(self.bookmark_rows()?.into_iter().map(|(_, b)| b).collect())
    }

    /// The bookmarks directly in `folder` (`None`: the top level), newest
    /// first, `limit` after `offset`. Decrypts only that page.
    pub fn bookmarks_in(
        &mut self,
        folder: Option<FolderId>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Bookmark>, Error> {
        let folder = to_id(folder);
        let marks = self.load_marks()?;
        if !marks.has_folder(folder) {
            return Err(Error::UnknownFolder);
        }
        let page: Vec<(Key, BookmarkMeta)> = marks
            .newest_in(folder, offset, limit)
            .filter_map(|(k, _)| marks.get(k).map(|m| (*k, m)))
            .collect();
        let mut out = Vec::with_capacity(page.len());
        for (key, meta) in page {
            if let Some(b) = self.bookmark_row(&key, meta)? {
                out.push(b);
            }
        }
        Ok(out)
    }

    /// Every bookmark with its key, newest first. Rows that fail to
    /// decrypt are skipped: one damaged row must not hide the rest.
    pub(crate) fn bookmark_rows(&mut self) -> Result<Vec<(Key, Bookmark)>, Error> {
        let all = self.load_marks()?.all_newest();
        let mut out = Vec::with_capacity(all.len());
        for (key, meta) in all {
            if let Some(b) = self.bookmark_row(&key, meta)? {
                out.push((key, b));
            }
        }
        Ok(out)
    }

    fn bookmark_row(&self, key: &Key, meta: BookmarkMeta) -> Result<Option<Bookmark>, Error> {
        let row: Option<(Vec<u8>, Option<Vec<u8>>)> = self
            .conn
            .prepare_cached("SELECT url, title FROM bookmarks WHERE url_key = ?1")?
            .query_row(params![&key[..]], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((url, title)) = row else {
            return Ok(None);
        };
        let url = self.keys.open_string(&url, &ctx(b"bu", key));
        let title = title
            .map(|t| self.keys.open_string(&t, &ctx(b"bt", key)))
            .transpose();
        Ok(match (url, title) {
            (Ok(url), Ok(title)) => Some(Bookmark {
                url,
                title,
                created_ms: meta.created_ms,
                folder: from_id(meta.folder),
            }),
            _ => None,
        })
    }
}
