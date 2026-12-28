#![forbid(unsafe_code)]
//! Page zoom per site across the boundary (ADR 0026).

use pb_api::TabId;

use crate::{BrowserCore, BrowserError};

/// A site with a remembered zoom, for the site settings screen.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SiteZoomInfo {
    /// The site.
    pub site: String,
    /// Its zoom in percent.
    pub percent: u16,
}

// The site is browsing data: never print it.
impl std::fmt::Debug for SiteZoomInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SiteZoomInfo({}%)", self.percent)
    }
}

/// The zoom steps, in percent, for a zoom menu or slider.
#[uniffi::export]
pub fn zoom_levels() -> Vec<u16> {
    pb_api::ZOOM_LEVELS.to_vec()
}

#[uniffi::export]
impl BrowserCore {
    /// The zoom of the page in `tab`, in percent.
    pub fn page_zoom(&self, tab: u64) -> Result<u16, BrowserError> {
        Ok(self.lock().page_zoom(TabId(tab))?)
    }

    /// Zoom in on the site shown in `tab`; every tab on the site follows.
    /// Returns the new zoom. Save the settings afterwards (zoom from
    /// normal tabs is part of `export_settings`).
    pub fn zoom_in(&self, tab: u64) -> Result<u16, BrowserError> {
        Ok(self.lock().zoom_in(TabId(tab))?)
    }

    /// Zoom out on the site shown in `tab`. Returns the new zoom.
    pub fn zoom_out(&self, tab: u64) -> Result<u16, BrowserError> {
        Ok(self.lock().zoom_out(TabId(tab))?)
    }

    /// Back to 100% on the site shown in `tab`.
    pub fn reset_zoom(&self, tab: u64) -> Result<u16, BrowserError> {
        Ok(self.lock().reset_zoom(TabId(tab))?)
    }

    /// Sites zoomed from normal tabs, sorted by site.
    pub fn zoomed_sites(&self) -> Vec<SiteZoomInfo> {
        self.lock()
            .zoomed_sites()
            .into_iter()
            .map(|(site, percent)| SiteZoomInfo { site, percent })
            .collect()
    }

    /// Forget the zoom of `site`; its open tabs go back to 100%.
    pub fn forget_site_zoom(&self, site: String) {
        self.lock().forget_site_zoom(&site);
    }
}
