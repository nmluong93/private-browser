//! Encrypted local data for the Private Browser core: history and
//! bookmarks, plus the address-bar suggestions built from them.
//!
//! Stored in SQLite with every URL and title encrypted
//! (XChaCha20-Poly1305) under a key kept in the platform secure store
//! (ADR 0006). Private tabs never reach this crate.

mod bookmark_io;
mod bookmark_read;
mod bookmark_write;
mod bookmarks;
mod crypto;
mod error;
mod folders;
mod forget;
mod history;
mod marks;
mod schema;
mod sealed;
mod store;
mod suggest;
mod types;
mod visits;

pub use bookmark_read::MAX_IMPORT_BYTES;
pub use crypto::KEY_NAME;
pub use error::Error;
pub use history::HistoryRange;
pub use marks::{MAX_FOLDER_DEPTH, MAX_FOLDERS};
pub use sealed::{FileSealer, MAX_SEALED_BYTES, SealedKind};
pub use store::{DataStore, MAX_BOOKMARKS, MAX_HISTORY, MAX_TITLE_BYTES, MAX_URL_BYTES};
pub use types::{
    Bookmark, BookmarkFolder, FolderId, HistoryEntry, HistoryUpdate, ImportSummary, Suggestion,
};
