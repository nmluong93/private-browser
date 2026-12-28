use thiserror::Error;

/// Errors from the data store. Variants carry codes only, never URLs,
/// titles or key material.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// SQLite failed; the value is its extended result code.
    #[error("storage error {0}")]
    Storage(i32),
    /// The secure store or the platform's random source failed.
    #[error(transparent)]
    Port(#[from] pb_ports::PortError),
    /// The stored key has the wrong size.
    #[error("stored data key is invalid")]
    InvalidKey,
    /// A stored value failed authentication: corrupted or tampered with.
    #[error("stored data failed integrity check")]
    Corrupt,
    /// The database was written by a newer version of the app.
    #[error("database version {0} is not supported")]
    UnsupportedVersion(i64),
    /// A database file could not be deleted.
    #[error("file could not be deleted")]
    Io,
    /// The bookmark limit is reached.
    #[error("bookmark limit reached")]
    TooManyBookmarks,
    /// A URL or title is longer than the store accepts.
    #[error("value too long")]
    TooLong,
    /// Bookmarks must be `http(s)` addresses without spaces.
    #[error("not a web address")]
    NotWebUrl,
    /// The folder limit is reached.
    #[error("folder limit reached")]
    TooManyFolders,
    /// No folder has this id (it was removed, or never existed).
    #[error("no such folder")]
    UnknownFolder,
    /// The move would put a folder inside itself.
    #[error("a folder cannot go inside itself")]
    FolderCycle,
    /// Folders would nest deeper than `MAX_FOLDER_DEPTH`.
    #[error("folders nested too deep")]
    TooDeep,
    /// Another bookmark already has this URL.
    #[error("already bookmarked")]
    AlreadyBookmarked,
    /// An imported file is larger than `MAX_IMPORT_BYTES`.
    #[error("file too large")]
    TooLarge,
    /// A site name that cannot be a host name.
    #[error("not a site name")]
    InvalidSite,
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        // Keep only the numeric code: messages can quote SQL values.
        match e {
            rusqlite::Error::SqliteFailure(f, _) => Self::Storage(f.extended_code.get()),
            _ => Self::Storage(-1),
        }
    }
}
