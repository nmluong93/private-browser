//! Importing and exporting bookmark files (ADR 0018).

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use crate::bookmark_read::{self, MAX_IMPORT_BYTES};
use crate::bookmark_write;
use crate::bookmarks::to_id;
use crate::marks::{self, BookmarkMeta, FolderMeta, MAX_FOLDER_DEPTH, MAX_FOLDERS, folder_key};
use crate::schema::coarse;
use crate::store::{DataStore, MAX_BOOKMARKS};
use crate::{Error, FolderId, ImportSummary};

impl DataStore {
    /// Every bookmark and folder as a bookmark file (the Netscape format
    /// all browsers import). The file holds URLs and titles in the clear:
    /// shells write it only where the user chose, never to a shared or
    /// cloud location on their own.
    pub fn export_bookmarks_html(&mut self) -> Result<String, Error> {
        let folders = self.folders()?;
        let slot: HashMap<FolderId, usize> =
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
        let rows: Vec<bookmark_write::ExportMark<'_>> = marks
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
        Ok(bookmark_write::write(&tree, &rows))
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
        let parsed = bookmark_read::parse(html, depth_left, now);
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
        let mut seen = HashSet::new();
        let mut room = MAX_BOOKMARKS.saturating_sub(self.load_marks()?.len());
        for (i, m) in parsed.bookmarks.iter().enumerate() {
            let key = self.keys.index(&m.url)?;
            let marks = self.load_marks()?;
            if marks.get(&key).is_some() || !seen.insert(key) || room == 0 {
                summary.skipped = summary.skipped.saturating_add(1);
                continue;
            }
            room -= 1;
            let meta = BookmarkMeta {
                created_ms: m.added_ms.unwrap_or(now),
                seq: marks.next_seq(),
                folder: m.folder.and_then(|i| ids.get(i).copied()).unwrap_or(into),
            };
            let (url_blob, title_blob) = self.seal_url_title(&key, &m.url, m.title.as_deref())?;
            let meta_blob = self.seal_meta(&key, meta)?;
            new_marks.push((key, meta, url_blob, title_blob, meta_blob, i));
        }
        let tx = self.conn.transaction()?;
        for (id, _, name, meta) in &new_folders {
            tx.prepare_cached("INSERT INTO bookmark_folders (id, name, meta) VALUES (?1, ?2, ?3)")?
                .execute(params![&folder_key(*id)[..], name, meta])?;
        }
        for (key, _, url, title, meta, _) in &new_marks {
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
        // Nothing after the commit can fail: the keys were computed before
        // it, so the tree and the suggestions always match the file.
        for (key, meta, ..) in &new_marks {
            marks.insert(*key, *meta);
        }
        if let Some(index) = self.index.as_mut() {
            for (key, .., i) in &new_marks {
                if let Some(m) = parsed.bookmarks.get(*i) {
                    index.set_bookmarked(*key, &m.url, m.title.as_deref(), true);
                }
            }
        }
        Ok(summary)
    }
}
