//! Privacy policy for the Private Browser core: defaults and link cleaning.
//!
//! This crate is pure logic with no dependency on other core crates or on any
//! platform, so every rule here is unit-testable in isolation.

mod error;
mod link_cleaning;
mod navigation;
mod policy;

pub use error::Error;
pub use link_cleaning::{CleanedUrl, clean_url, is_tracking_param};
pub use navigation::prepare_navigation;
pub use policy::PrivacyPolicy;
