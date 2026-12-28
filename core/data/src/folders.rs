//! Bookmark folders (ADR 0018): random ids, sealed names, and a sealed
//! tree checked for loops and depth on every change.

use rusqlite::{OptionalExtension, params};

use crate::bookmarks::{check_name, from_id, to_id};
use crate::marks::{self, BookmarkMeta, FolderMeta, MAX_FOLDER_DEPTH, MAX_FOLDERS, folder_key};
use crate::store::DataStore;
use crate::suggest::Key;
use crate::{BookmarkFolder, Error, FolderId};

impl DataStore {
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
    pub(crate) fn new_folder_id(&mut self) -> Result<u64, Error> {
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
}
