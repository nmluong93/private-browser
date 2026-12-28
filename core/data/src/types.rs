/// A change to history reported by the core (`Core::take_history_updates`).
#[derive(Clone, PartialEq, Eq)]
pub struct HistoryUpdate {
    /// Page URL, already validated by the core.
    pub url: String,
    /// Page title, already sanitized.
    pub title: Option<String>,
    /// `true` for a finished page load (counts a visit); `false` for a
    /// title that arrived later (updates the title only).
    pub new_visit: bool,
}

/// One page in history.
#[derive(Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Page URL.
    pub url: String,
    /// Last known title.
    pub title: Option<String>,
    /// How many times the page was loaded.
    pub visits: u32,
    /// Last load, in milliseconds since the Unix epoch, rounded down to
    /// the hour (the store keeps no finer time).
    pub last_visit_ms: u64,
}

/// One bookmark.
#[derive(Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// Page URL.
    pub url: String,
    /// Title shown in the bookmark list.
    pub title: Option<String>,
    /// When it was added, in milliseconds since the Unix epoch, rounded
    /// down to the hour.
    pub created_ms: u64,
    /// The folder it is in; `None` for the top level.
    pub folder: Option<FolderId>,
}

/// A bookmark folder's id: random, so ids say nothing about when or in
/// which order folders were made. Never 0 (0 stands for the top level in
/// the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FolderId(pub u64);

/// A bookmark folder.
#[derive(Clone, PartialEq, Eq)]
pub struct BookmarkFolder {
    /// Its id.
    pub id: FolderId,
    /// Name shown in the bookmark list.
    pub name: String,
    /// The folder it is in; `None` for the top level.
    pub parent: Option<FolderId>,
}

/// What [`DataStore::import_bookmarks_html`](crate::DataStore::import_bookmarks_html)
/// did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Bookmarks added.
    pub bookmarks: u32,
    /// Folders added.
    pub folders: u32,
    /// Entries left out: already bookmarked, not an `http(s)` link, too
    /// long, or over a limit.
    pub skipped: u32,
}

/// An address-bar suggestion.
#[derive(Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// URL to load.
    pub url: String,
    /// Title to show.
    pub title: Option<String>,
    /// The page is bookmarked.
    pub bookmarked: bool,
}

// URLs and titles are browsing data: Debug shows no content.
macro_rules! opaque_debug {
    ($($t:ty),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        }
    )*};
}
opaque_debug!(
    HistoryUpdate,
    HistoryEntry,
    Bookmark,
    BookmarkFolder,
    Suggestion
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_urls_and_titles() {
        let s = Suggestion {
            url: "https://secret.example/".into(),
            title: Some("Secret".into()),
            bookmarked: true,
        };
        assert_eq!(format!("{s:?}"), "Suggestion");
    }
}
