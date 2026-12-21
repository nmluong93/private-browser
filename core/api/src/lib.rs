//! Public facade of the Private Browser core, used by every platform shell.
//!
//! This is the only crate shells depend on. It wires the domain crates
//! together and executes state effects through the engine port. UniFFI
//! bindings will be generated from this crate (see ADR 0001).
//!
//! The public API follows semver; record every change in `CHANGELOG.md`.

mod core;
mod error;
mod session;
mod settings;
mod shields;

pub use crate::core::Core;
pub use error::{DataError, Error};
pub use pb_ports::{
    EngineCapabilities, EngineEvent, EnginePort, EnginePrivacy, ShieldsTarget, TabId,
};
pub use pb_privacy::Error as PrivacyError;
pub use pb_privacy::{AddressInput, PrivacyPolicy, SearchEngine};
pub use pb_shields::Error as ShieldsError;
pub use pb_shields::{
    BlockingStrategy, Compiled, Decision, FilterList, Matcher, RequestInfo, ResourceType,
    SharedMatcher, SiteExceptions, compile,
};
pub use pb_state::Error as StateError;
pub use pb_state::{BrowserState, Command, MAX_TABS, RestoredTab, Tab};
pub use session::MAX_SESSION_BYTES;
pub use settings::{MAX_SETTINGS_BYTES, Settings};
pub use shields::ShieldsStatus;
