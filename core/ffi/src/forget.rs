#![forbid(unsafe_code)]
//! Crash-safe Burn and "Forget this site" on the history store
//! (ADR 0020). Every call does disk I/O: call from the store's
//! background queue.

use pb_api::DataStore;

use crate::{BrowserData, BrowserError};

#[uniffi::export]
impl BrowserData {
    /// Mark, durably, that a Burn is starting. Call before
    /// `BrowserCore::dispatch(Burn)`; `finish_burn` clears the mark.
    pub fn begin_burn(&self) -> Result<(), BrowserError> {
        self.call(DataStore::begin_burn)
    }

    /// Whether a Burn started and did not finish. Pass it to
    /// `BrowserCore::on_launch` at launch.
    pub fn burn_pending(&self) -> Result<bool, BrowserError> {
        self.call(|s| s.burn_pending())
    }

    /// The Burn is complete (history cleared, session deleted, settings
    /// saved): clear the mark.
    pub fn finish_burn(&self) -> Result<(), BrowserError> {
        self.call(DataStore::finish_burn)
    }

    /// Forget the history of `site` (from `BrowserCore::forget_site`) and
    /// its subdomains; bookmarks stay. Returns how many pages went.
    pub fn forget_site(&self, site: String) -> Result<u32, BrowserError> {
        let n = self.call(|s| s.forget_site(&site))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}
