//! Port interfaces between the Private Browser core and each platform shell.
//!
//! The core talks to the outside world only through the traits in this crate
//! (rule 4 in `CLAUDE.md`). Each shell implements every port with a real
//! adapter (WKWebView, GeckoView, Keychain, ...) and must pass the matching
//! suite in [`conformance`] in CI.
//!
//! Ports take `&self` and are `Send + Sync` so they can later be exported as
//! UniFFI callback interfaces; adapters use interior mutability.

mod capabilities;
mod engine;
mod error;
mod platform;
mod secure_store;
mod shields_target;

#[cfg(any(test, feature = "fakes"))]
pub mod conformance;
#[cfg(any(test, feature = "fakes"))]
pub mod fakes;

pub use capabilities::EngineCapabilities;
pub use engine::{EngineEvent, EnginePort, EnginePrivacy, FindRequest, LoadError, TabId};
pub use error::PortError;
pub use platform::PlatformPort;
pub use secure_store::SecureStore;
pub use shields_target::{RuleFormat, RulePayload, ShieldsTarget};
