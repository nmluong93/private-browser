//! Browser state for the Private Browser core: tabs and navigation.
//!
//! State changes only through [`BrowserState::apply`], which takes a
//! [`Command`] from the UI and returns the [`Effect`]s the engine must perform
//! (rule 3 in `CLAUDE.md`). This crate never calls a port itself, which keeps
//! it pure and trivially testable; `pb-api` executes the effects.

mod command;
mod error;
mod state;

pub use command::{Command, Effect};
pub use error::Error;
pub use state::{BrowserState, Tab};
