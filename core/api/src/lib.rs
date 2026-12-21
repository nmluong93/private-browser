//! Public facade of the Private Browser core, used by every platform shell.
//!
//! This is the only crate shells depend on. It wires the domain crates
//! together and executes state effects through the engine port. UniFFI
//! bindings will be generated from this crate (see ADR 0001).
//!
//! The public API follows semver; record every change in `CHANGELOG.md`.

mod core;
mod error;

pub use crate::core::Core;
pub use error::Error;
pub use pb_ports::{EngineCapabilities, EnginePort, ShieldsTarget, TabId};
pub use pb_privacy::PrivacyPolicy;
pub use pb_shields::Error as ShieldsError;
pub use pb_shields::{
    BlockingStrategy, Compiled, Decision, FilterList, Matcher, RequestInfo, ResourceType,
    SharedMatcher, compile,
};
pub use pb_state::{BrowserState, Command, Tab};
