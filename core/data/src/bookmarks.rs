//! Bookmarks and bookmark folders (ADR 0018).
//!
//! URLs, titles and folder names are sealed like history (ADR 0006); when
//! a bookmark was added, the bookmark order, each bookmark's folder and
//! each folder's parent are sealed in `meta` ([`crate::marks`]). The tree
//! is read into memory once per store; every write updates the file in
//! one statement or transaction, then the tree.

use rusqlite::{OptionalExtension, params};

use crate::bookmark_html::{self, MAX_IMPORT_BYTES};
use crate::marks::{
    self, BookmarkMeta, FolderMeta, MAX_FOLDER_DEPTH, MAX_FOLDERS, Marks, ROOT, folder_key,
};
use crate::schema::coarse;
use crate::store::{DataStore, MAX_BOOKMARKS, MAX_TITLE_BYTES, check, count, ctx};
use crate::suggest::Key;
use crate::{Bookmark, BookmarkFolder, Error, FolderId, ImportSummary};

fn to_id(folder: Option<FolderId>) -> u64 {
    folder.map_or(ROOT, |f| f.0)
}

fn from_id(id: u64) -> Option<FolderId> {
    (id != ROOT).then_some(FolderId(id))
}

fn check_name(name: &str) -> Result<(), Error> {
    if name.len() > MAX_TITLE_BYTES {
        return Err(Error::TooLong);
    }
    Ok(())
}

impl DataStore {
    /// Read the bookmark tree from the file, once.
    fn load_marks(&mut self) -> Result<&mut Marks, Error> {
        if self.marks.is_none() {
            self.marks = Some(Marks::load(&self.conn, &self.keys)?);
        }
        self.marks.as_mut().ok_or(Error::Corrupt)
    }

    fn seal_meta(&self, key: &Key, meta: BookmarkMeta) -> Result<Vec<u8>, Error> {
        marks::seal_bookmark(&self.keys, self.platform.as_ref(), key, meta)
    }

    fn seal_url_title(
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

    fn seal_name(&self, id: u64, name: &str) -> Result<Vec<u8>, Error> {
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
        check(url, title)?;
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
        check(new_url, title)?;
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

    /// Make a folder named `name` in `parent` (`None`: the top level).
    pub fn create_folder(
        &mut self,
        name: &str,
        parent: Option<FolderId>,
    ) -> Result<FolderId, Error> {
        check_name(name)?;
        let parent = to_id(parent);
        let marks = self.load_marks()?;
        if !marks.has_folder(parent) {
            return Err(Error::UnknownFolder);
        }
        if marks.folder_count() >= MAX_FOLDERS {
            return Err(Error::TooManyFolders);
        }
        if marks.depth(parent).unwrap_or(MAX_FOLDER_DEPTH) >= MAX_FOLDER_DEPTH {
            return Err(Error::TooDeep);
        }
        let id = self.new_folder_id()?;
        let meta = FolderMeta {
            parent,
            seq: self.load_marks()?.next_seq(),
        };
        let name_blob = self.seal_name(id, name)?;
        let meta_blob = marks::seal_folder(&self.keys, self.platform.as_ref(), id, meta)?;
        self.conn.execute(
            "INSERT INTO bookmark_folders (id, name, meta) VALUES (?1, ?2, ?3)",
            params![&folder_key(id)[..], name_blob, meta_blob],
        )?;
        self.load_marks()?.set_folder(id, meta);
        Ok(FolderId(id))
    }

    /// A random id no folder has.
    fn new_folder_id(&mut self) -> Result<u64, Error> {
        loop {
            let mut buf = [0u8; 8];
            self.platform.fill_random(&mut buf)?;
            let id = u64::from_be_bytes(buf);
            if !self.load_marks()?.has_folder(id) {
                return Ok(id);
            }
        }
    }

    /// Rename a folder. Returns `false` if there is no such folder.
    pub fn rename_folder(&mut self, folder: FolderId, name: &str) -> Result<bool, Error> {
        check_name(name)?;
        if self.load_marks()?.folder(folder.0).is_none() {
            return Ok(false);
        }
        let blob = self.seal_name(folder.0, name)?;
        self.conn.execute(
            "UPDATE bookmark_folders SET name = ?1 WHERE id = ?2",
            params![blob, &folder_key(folder.0)[..]],
        )?;
        Ok(true)
    }

    /// Move a folder, with everything in it, into `parent` (`None`: the
    /// top level). Returns `false` if there is no such folder.
    pub fn move_folder(
        &mut self,
        folder: FolderId,
        parent: Option<FolderId>,
    ) -> Result<bool, Error> {
        let parent = to_id(parent);
        let marks = self.load_marks()?;
        let Some(mut meta) = marks.folder(folder.0) else {
            return Ok(false);
        };
        if !marks.has_folder(parent) {
            return Err(Error::UnknownFolder);
        }
        if marks.is_within(parent, folder.0) {
            return Err(Error::FolderCycle);
        }
        let depth = marks.depth(parent).unwrap_or(MAX_FOLDER_DEPTH);
        if depth + marks.height(folder.0) > MAX_FOLDER_DEPTH {
            return Err(Error::TooDeep);
        }
        meta.parent = parent;
        let blob = marks::seal_folder(&self.keys, self.platform.as_ref(), folder.0, meta)?;
        self.conn.execute(
            "UPDATE bookmark_folders SET meta = ?1 WHERE id = ?2",
            params![blob, &folder_key(folder.0)[..]],
        )?;
        self.load_marks()?.set_folder(folder.0, meta);
        Ok(true)
    }

    /// Remove a folder. Nothing in it is lost: its bookmarks and folders
    /// move up to its parent. Returns `false` if there is no such folder.
    pub fn remove_folder(&mut self, folder: FolderId) -> Result<bool, Error> {
        let marks = self.load_marks()?;
        let Some(gone) = marks.folder(folder.0) else {
            return Ok(false);
        };
        let sub: Vec<(u64, FolderMeta)> = marks
            .child_folders(folder.0)
            .into_iter()
            .filter_map(|id| marks.folder(id).map(|m| (id, m)))
            .collect();
        let inside: Vec<(Key, BookmarkMeta)> = marks
            .child_bookmarks(folder.0)
            .into_iter()
            .filter_map(|k| marks.get(&k).map(|m| (k, m)))
            .collect();
        let p = self.platform.as_ref();
        let mut moved_folders = Vec::with_capacity(sub.len());
        for (id, mut meta) in sub {
            meta.parent = gone.parent;
            let blob = marks::seal_folder(&self.keys, p, id, meta)?;
            moved_folders.push((id, meta, blob));
        }
        let mut moved_marks = Vec::with_capacity(inside.len());
        for (key, mut meta) in inside {
            meta.folder = gone.parent;
            let blob = marks::seal_bookmark(&self.keys, p, &key, meta)?;
            moved_marks.push((key, meta, blob));
        }
        let tx = self.conn.transaction()?;
        for (id, _, blob) in &moved_folders {
            tx.prepare_cached("UPDATE bookmark_folders SET meta = ?1 WHERE id = ?2")?
                .execute(params![blob, &folder_key(*id)[..]])?;
        }
        for (key, _, blob) in &moved_marks {
            tx.prepare_cached("UPDATE bookmarks SET meta = ?1 WHERE url_key = ?2")?
                .execute(params![blob, &key[..]])?;
        }
        tx.execute(
            "DELETE FROM bookmark_folders WHERE id = ?1",
            params![&folder_key(folder.0)[..]],
        )?;
        tx.commit()?;
        let marks = self.load_marks()?;
        for (id, meta, _) in moved_folders {
            marks.set_folder(id, meta);
        }
        for (key, meta, _) in moved_marks {
            marks.insert(key, meta);
        }
        marks.remove_folder(folder.0);
        Ok(true)
    }

    /// Every folder, oldest first (shells sort for display). Folders whose
    /// name fails to decrypt are listed without a name.
    pub fn folders(&mut self) -> Result<Vec<BookmarkFolder>, Error> {
        let all = self.load_marks()?.folders_in_order();
        let mut out = Vec::with_capacity(all.len());
        for (id, meta) in all {
            let blob: Option<Vec<u8>> = self
                .conn
                .prepare_cached("SELECT name FROM bookmark_folders WHERE id = ?1")?
                .query_row(params![&folder_key(id)[..]], |r| r.get(0))
                .optional()?;
            let name = blob
                .and_then(|b| {
                    self.keys
                        .open_string(&b, &marks::context(b"fn", &folder_key(id)))
                        .ok()
                })
                .unwrap_or_default();
            out.push(BookmarkFolder {
                id: FolderId(id),
                name,
                parent: from_id(meta.parent),
            });
        }
        Ok(out)
    }

    /// Every bookmark and folder as a bookmark file (the Netscape format
    /// all browsers import). The file holds URLs and titles in the clear:
    /// shells write it only where the user chose, never to a shared or
    /// cloud location on their own.
    pub fn export_bookmarks_html(&mut self) -> Result<String, Error> {
        let folders = self.folders()?;
        let slot: std::collections::HashMap<FolderId, usize> =
            folders.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
        let tree: Vec<(&str, Option<usize>)> = folders
            .iter()
            .map(|f| {
                (
                    f.name.as_str(),
                    f.parent.and_then(|p| slot.get(&p).copied()),
                )
            })
            .collect();
        let mut marks = self.bookmarks()?;
        marks.reverse();
        let rows: Vec<bookmark_html::ExportMark<'_>> = marks
            .iter()
            .map(|b| {
                (
                    b.url.as_str(),
                    b.title.as_deref(),
                    b.created_ms,
                    b.folder.and_then(|f| slot.get(&f).copied()),
                )
            })
            .collect();
        Ok(bookmark_html::write(&tree, &rows))
    }

    /// Import a bookmark file (Netscape format, from any browser) into
    /// `into` (`None`: the top level), in one transaction. Pages already
    /// bookmarked, links that are not `http(s)` and entries over a limit
    /// are skipped; folders nested too deep merge into their parent.
    pub fn import_bookmarks_html(
        &mut self,
        html: &str,
        into: Option<FolderId>,
    ) -> Result<ImportSummary, Error> {
        if html.len() > MAX_IMPORT_BYTES {
            return Err(Error::TooLarge);
        }
        let into = to_id(into);
        let now = coarse(self.platform.now_unix_ms());
        let marks = self.load_marks()?;
        if !marks.has_folder(into) {
            return Err(Error::UnknownFolder);
        }
        let depth_left = MAX_FOLDER_DEPTH.saturating_sub(marks.depth(into).unwrap_or(0));
        let parsed = bookmark_html::parse(html, depth_left);
        let mut summary = ImportSummary {
            skipped: parsed.skipped,
            ..ImportSummary::default()
        };
        // Folder index in the file -> id in the store.
        let mut ids: Vec<u64> = Vec::with_capacity(parsed.folders.len());
        let mut new_folders = Vec::new();
        let mut folder_room = MAX_FOLDERS.saturating_sub(marks.folder_count());
        for (name, parent) in &parsed.folders {
            let parent = parent.and_then(|i| ids.get(i).copied()).unwrap_or(into);
            if folder_room == 0 {
                ids.push(parent);
                summary.skipped = summary.skipped.saturating_add(1);
                continue;
            }
            folder_room -= 1;
            let id = loop {
                let id = self.new_folder_id()?;
                if !ids.contains(&id) {
                    break id;
                }
            };
            let meta = FolderMeta {
                parent,
                seq: self.load_marks()?.next_seq(),
            };
            let name_blob = self.seal_name(id, name)?;
            let meta_blob = marks::seal_folder(&self.keys, self.platform.as_ref(), id, meta)?;
            ids.push(id);
            new_folders.push((id, meta, name_blob, meta_blob));
        }
        let mut new_marks = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut room = MAX_BOOKMARKS.saturating_sub(self.load_marks()?.len());
        for (url, title, folder) in &parsed.bookmarks {
            let key = self.keys.index(url)?;
            let marks = self.load_marks()?;
            if marks.get(&key).is_some() || !seen.insert(key) || room == 0 {
                summary.skipped = summary.skipped.saturating_add(1);
                continue;
            }
            room -= 1;
            let meta = BookmarkMeta {
                created_ms: now,
                seq: marks.next_seq(),
                folder: folder.and_then(|i| ids.get(i).copied()).unwrap_or(into),
            };
            let (url_blob, title_blob) = self.seal_url_title(&key, url, title.as_deref())?;
            let meta_blob = self.seal_meta(&key, meta)?;
            new_marks.push((key, meta, url_blob, title_blob, meta_blob));
        }
        let tx = self.conn.transaction()?;
        for (id, _, name, meta) in &new_folders {
            tx.prepare_cached("INSERT INTO bookmark_folders (id, name, meta) VALUES (?1, ?2, ?3)")?
                .execute(params![&folder_key(*id)[..], name, meta])?;
        }
        for (key, _, url, title, meta) in &new_marks {
            tx.prepare_cached(
                "INSERT INTO bookmarks (url_key, url, title, meta) VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![&key[..], url, title, meta])?;
        }
        tx.commit()?;
        summary.folders = u32::try_from(new_folders.len()).unwrap_or(u32::MAX);
        summary.bookmarks = u32::try_from(new_marks.len()).unwrap_or(u32::MAX);
        let marks = self.load_marks()?;
        for (id, meta, ..) in new_folders {
            marks.set_folder(id, meta);
        }
        let mut by_key = std::collections::HashMap::with_capacity(new_marks.len());
        for (key, meta, ..) in new_marks {
            marks.insert(key, meta);
            by_key.insert(key, ());
        }
        if let Some(index) = self.index.as_mut() {
            for (url, title, _) in &parsed.bookmarks {
                let key = self.keys.index(url)?;
                if by_key.remove(&key).is_some() {
                    index.set_bookmarked(key, url, title.as_deref(), true);
                }
            }
        }
        Ok(summary)
    }
}
