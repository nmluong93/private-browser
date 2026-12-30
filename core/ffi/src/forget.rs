#![forbid(unsafe_code)]
//! Crash-safe Burn and "Forget this site" on the history store
//! (ADR 0020). Every call does disk I/O: call from the store's
//! background queue.

use pb_api::DataStore;

use crate::{BrowserData, BrowserError};

#[uniffi::export]
impl BrowserData {
    /// Mark, durably, that a Burn is starting. Call before
    /// `BrowserCore::dispatch(Burn)`; `finish_burn` clears the mark. Order
    /// and failure rules: `pb_api::Core::burn` and ADR 0020.
    pub fn begin_burn(&self) -> Result<(), BrowserError> {
        self.call(DataStore::begin_burn)
    }

    /// Whether a Burn started and did not finish. Pass it to
    /// `BrowserCore::on_launch` at launch; if this call fails, pass `true`.
    pub fn burn_pending(&self) -> Result<bool, BrowserError> {
        self.call(|s| s.burn_pending())
    }

    /// The Burn is complete: call only after history was cleared, the
    /// session deleted and the settings saved, all successfully.
    pub fn finish_burn(&self) -> Result<(), BrowserError> {
        self.call(DataStore::finish_burn)
    }

    /// Forget the history of `site` (from `BrowserCore::forget_site`) and
    /// its subdomains; bookmarks stay. Returns how many pages went. On the
    /// same serial queue as `record`; if it fails, tell the user and retry
    /// with the same site.
    pub fn forget_site(&self, site: String) -> Result<u32, BrowserError> {
        let n = self.call(|s| s.forget_site(&site))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}

/// What to show for `url` in the address bar and in lists: its host, with
/// an unusual port. Never another part of the URL. `None` for non-web URLs.
#[uniffi::export]
pub fn display_host(url: String) -> Option<String> {
    pb_api::display_host(&url)
}

/// The registrable domain containing `site`, for
/// `EngineAdapter::clear_site_data` on engines that clear by registrable
/// domain (GeckoView's `clearDataFromBaseDomain`).
#[uniffi::export]
pub fn registrable_domain(site: String) -> String {
    pb_api::registrable_domain(&site)
}
