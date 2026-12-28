//! Encrypted local data for the Private Browser core: history and
//! bookmarks, plus the address-bar suggestions built from them.
//!
//! Stored in SQLite with every URL and title encrypted
//! (XChaCha20-Poly1305) under a key kept in the platform secure store
//! (ADR 0006). Private tabs never reach this crate.

mod crypto;
mod error;
mod history;
mod schema;
mod sealed;
mod store;
mod suggest;
mod types;
mod visits;

pub use crypto::KEY_NAME;
pub use error::Error;
pub use history::HistoryRange;
pub use sealed::{FileSealer, MAX_SEALED_BYTES, SealedKind};
pub use store::{DataStore, MAX_BOOKMARKS, MAX_HISTORY, MAX_TITLE_BYTES, MAX_URL_BYTES};
pub use types::{Bookmark, HistoryEntry, HistoryUpdate, Suggestion};
