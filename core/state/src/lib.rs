//! Browser state for the Private Browser core: tabs, navigation and the
//! engine's reports about them.
//!
//! State changes only through [`BrowserState::apply`], which takes a
//! [`Command`] from the UI and returns the [`Effect`]s the engine must perform
//! (rule 3 in `CLAUDE.md`), and [`BrowserState::apply_event`], which folds in
//! what the engine reported. This crate never calls a port itself, which
//! keeps it pure and trivially testable; `pb-api` executes the effects.

mod address;
mod command;
mod error;
mod events;
mod state;
mod tab;

pub use command::{Command, Effect, RestoredTab};
pub use error::Error;
pub use state::{BrowserState, MAX_CLOSED_TABS, MAX_TAB_QUERY_BYTES, MAX_TABS, RecentlyClosed};
pub use tab::{
    FindInPage, MAX_AUDIBLE_SPARED, MAX_FIND_QUERY_CHARS, MAX_TITLE_CHARS, Tab, sanitize_title,
};
