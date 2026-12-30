//! Privacy policy for the Private Browser core: defaults, link cleaning and
//! address-bar input.
//!
//! This crate is pure logic with no dependency on other core crates or on any
//! platform, so every rule here is unit-testable in isolation.

mod address_bar;
mod error;
mod fingerprint;
mod link_cleaning;
mod navigation;
mod permissions;
mod policy;
mod retention;
mod zoom;

pub use address_bar::{
    AddressInput, MAX_INPUT_BYTES, MAX_PAGE_URL_BYTES, SearchEngine, display_host, interpret_input,
    site_host, validate_page_url,
};
pub use error::Error;
pub use fingerprint::{FINGERPRINT_KEY_BYTES, FingerprintKeys, FingerprintPlan};
pub use link_cleaning::{CleanedUrl, clean_url, is_tracking_param};
pub use navigation::prepare_navigation;
pub use permissions::{MAX_PERMISSION_SITES, Permission, PermissionChoice, SitePermissions};
pub use policy::PrivacyPolicy;
pub use retention::{HistoryRetention, TabRetention};
pub use zoom::{DEFAULT_ZOOM, MAX_ZOOM_SITES, SiteZoom, ZOOM_LEVELS, zoom_in, zoom_out};
