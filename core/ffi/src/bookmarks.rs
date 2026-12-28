#![forbid(unsafe_code)]
//! Bookmark folders, editing, and bookmark files for shells (ADR 0018).

use pb_api as api;

use crate::{BookmarkInfo, BrowserData, BrowserError};

/// A bookmark folder. `id` is random and stable; `parent` is `None` at the
/// top level.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BookmarkFolderInfo {
    /// Folder id.
    pub id: u64,
    /// Name to show.
    pub name: String,
    /// The folder it is in, `None` at the top level.
    pub parent: Option<u64>,
}

impl std::fmt::Debug for BookmarkFolderInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BookmarkFolderInfo")
    }
}

/// What a bookmark import did, for the summary the shell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ImportSummaryInfo {
    /// Bookmarks added.
    pub bookmarks: u32,
    /// Folders added.
    pub folders: u32,
    /// Entries left out (already bookmarked, not a web link, over a limit).
    pub skipped: u32,
}

fn folder(id: Option<u64>) -> Option<api::FolderId> {
    id.map(api::FolderId)
}

pub(crate) fn bookmark_info(b: api::Bookmark) -> BookmarkInfo {
    BookmarkInfo {
        url: b.url,
        title: b.title,
        created_ms: b.created_ms,
        folder: b.folder.map(|f| f.0),
    }
}

#[uniffi::export]
impl BrowserData {
    /// Bookmark a page in `folder` (`None`: the top level), or retitle it
    /// if it is already bookmarked (it stays where it is).
    pub fn add_bookmark_in(
        &self,
        url: String,
        title: Option<String>,
        folder_id: Option<u64>,
    ) -> Result<(), BrowserError> {
        self.call(|s| s.add_bookmark_in(&url, title.as_deref(), folder(folder_id)))
    }

    /// Change a bookmark's URL and title; it keeps its folder and place.
    /// Returns `false` if `url` is not bookmarked.
    pub fn update_bookmark(
        &self,
        url: String,
        new_url: String,
        title: Option<String>,
    ) -> Result<bool, BrowserError> {
        self.call(|s| s.update_bookmark(&url, &new_url, title.as_deref()))
    }

    /// Move a bookmark to `folder_id` (`None`: the top level).
    pub fn move_bookmark(&self, url: String, folder_id: Option<u64>) -> Result<bool, BrowserError> {
        self.call(|s| s.move_bookmark(&url, folder(folder_id)))
    }

    /// One page of the bookmarks directly in a folder, newest first. Use
    /// this for folder views; it decrypts only the page.
    pub fn bookmarks_in(
        &self,
        folder_id: Option<u64>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<BookmarkInfo>, BrowserError> {
        let marks = self.call(|s| {
            s.bookmarks_in(
                folder(folder_id),
                usize::try_from(limit).unwrap_or(usize::MAX),
                usize::try_from(offset).unwrap_or(usize::MAX),
            )
        })?;
        Ok(marks.into_iter().map(bookmark_info).collect())
    }

    /// Number of bookmarks in all folders.
    pub fn bookmark_count(&self) -> Result<u64, BrowserError> {
        let n = self.call(|s| s.bookmark_count())?;
        Ok(u64::try_from(n).unwrap_or(u64::MAX))
    }

    /// Every folder, oldest first; the shell sorts for display.
    pub fn folders(&self) -> Result<Vec<BookmarkFolderInfo>, BrowserError> {
        let all = self.call(|s| s.folders())?;
        Ok(all
            .into_iter()
            .map(|f| BookmarkFolderInfo {
                id: f.id.0,
                name: f.name,
                parent: f.parent.map(|p| p.0),
            })
            .collect())
    }

    /// Make a folder in `parent` (`None`: the top level). Returns its id.
    pub fn create_folder(&self, name: String, parent: Option<u64>) -> Result<u64, BrowserError> {
        Ok(self.call(|s| s.create_folder(&name, folder(parent)))?.0)
    }

    /// Rename a folder. Returns `false` if there is no such folder.
    pub fn rename_folder(&self, folder_id: u64, name: String) -> Result<bool, BrowserError> {
        self.call(|s| s.rename_folder(api::FolderId(folder_id), &name))
    }

    /// Move a folder and everything in it into `parent`.
    pub fn move_folder(&self, folder_id: u64, parent: Option<u64>) -> Result<bool, BrowserError> {
        self.call(|s| s.move_folder(api::FolderId(folder_id), folder(parent)))
    }

    /// Remove a folder; what it held moves up one level, so nothing is
    /// lost and no confirmation is needed.
    pub fn remove_folder(&self, folder_id: u64) -> Result<bool, BrowserError> {
        self.call(|s| s.remove_folder(api::FolderId(folder_id)))
    }

    /// Every bookmark as a bookmark file other browsers import. It holds
    /// URLs in the clear: write it only where the user chose.
    pub fn export_bookmarks_html(&self) -> Result<String, BrowserError> {
        self.call(|s| s.export_bookmarks_html())
    }

    /// Import a bookmark file exported by any browser into `folder_id`
    /// (`None`: the top level). Background thread; files over
    /// `MAX_IMPORT_BYTES` are refused with `FileTooLarge`.
    pub fn import_bookmarks_html(
        &self,
        html: String,
        folder_id: Option<u64>,
    ) -> Result<ImportSummaryInfo, BrowserError> {
        let s = self.call(|s| s.import_bookmarks_html(&html, folder(folder_id)))?;
        Ok(ImportSummaryInfo {
            bookmarks: s.bookmarks,
            folders: s.folders,
            skipped: s.skipped,
        })
    }
}
