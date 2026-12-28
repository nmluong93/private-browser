//! Page zoom per site (ADR 0026).
//!
//! The core remembers the zoom the user chose for each site and sets it
//! on every tab showing that site: when the user zooms, when a tab moves
//! to another site, and when a tab gets a new engine view. Zoom from
//! normal tabs is saved with the settings; zoom from private tabs lives in
//! memory until the private session ends. Burn and "Forget this site"
//! forget it.

use std::collections::HashMap;

use pb_ports::TabId;
use pb_privacy::{DEFAULT_ZOOM, SiteZoom, site_host, zoom_in, zoom_out};

use crate::{Core, Error};

/// Zoom levels by site, and the zoom each live engine view has.
#[derive(Default)]
pub(crate) struct Zoom {
    /// From normal tabs; exported with the settings.
    pub(crate) saved: SiteZoom,
    /// From private tabs; never saved.
    private: SiteZoom,
    /// The zoom last set on each view; absent is the engine's 100%.
    /// Only views not at 100% are kept, so this stays small.
    applied: HashMap<TabId, u16>,
}

impl Zoom {
    fn sites(&self, private: bool) -> &SiteZoom {
        if private { &self.private } else { &self.saved }
    }

    fn sites_mut(&mut self, private: bool) -> &mut SiteZoom {
        if private {
            &mut self.private
        } else {
            &mut self.saved
        }
    }

    /// Forget zoom from private tabs: the private session ended.
    pub(crate) fn forget_private(&mut self) {
        self.private.clear();
    }

    /// Forget every zoom (Burn). Views keep their zoom until they close,
    /// which Burn does to every tab.
    pub(crate) fn clear(&mut self) {
        self.saved.clear();
        self.private.clear();
        self.applied.clear();
    }

    /// Forget the zoom of sites `pick` chooses. Returns whether saved
    /// zoom changed.
    pub(crate) fn forget_sites(&mut self, pick: impl Fn(&str) -> bool) -> bool {
        self.private.forget_sites(&pick);
        self.saved.forget_sites(pick)
    }

    /// A new engine view starts at 100%.
    pub(crate) fn new_view(&mut self, tab: TabId) {
        self.applied.remove(&tab);
    }

    /// Drop views of tabs that are gone.
    pub(crate) fn prune(&mut self, state: &pb_state::BrowserState) {
        if !self.applied.is_empty() {
            self.applied.retain(|t, _| state.tab(*t).is_some());
        }
    }
}

impl Core {
    /// The zoom of the page in `tab`, in percent.
    pub fn page_zoom(&self, tab: TabId) -> Result<u16, Error> {
        let (site, private) = self.zoom_site(tab)?;
        Ok(site.map_or(DEFAULT_ZOOM, |s| self.zoom.sites(private).get(&s)))
    }

    /// Zoom in on the site shown in `tab`. Returns the new zoom.
    pub fn zoom_in(&mut self, tab: TabId) -> Result<u16, Error> {
        self.change_zoom(tab, zoom_in)
    }

    /// Zoom out on the site shown in `tab`. Returns the new zoom.
    pub fn zoom_out(&mut self, tab: TabId) -> Result<u16, Error> {
        self.change_zoom(tab, zoom_out)
    }

    /// Back to 100% on the site shown in `tab`.
    pub fn reset_zoom(&mut self, tab: TabId) -> Result<u16, Error> {
        self.change_zoom(tab, |_| DEFAULT_ZOOM)
    }

    /// Sites zoomed from normal tabs and their zoom, sorted by site, for
    /// the site settings screen.
    pub fn zoomed_sites(&self) -> Vec<(String, u16)> {
        self.zoom
            .saved
            .iter()
            .map(|(s, z)| (s.to_owned(), z))
            .collect()
    }

    /// Forget the zoom of `site` (from the site settings screen) and show
    /// its open normal tabs at 100%. The shell then saves the settings.
    pub fn forget_site_zoom(&mut self, site: &str) {
        self.zoom.saved.forget_site(site);
        self.apply_site_zoom(site, false);
    }

    fn zoom_site(&self, tab: TabId) -> Result<(Option<String>, bool), Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        Ok((t.url.as_deref().and_then(site_host), t.private))
    }

    fn change_zoom(&mut self, tab: TabId, step: impl FnOnce(u16) -> u16) -> Result<u16, Error> {
        let (site, private) = self.zoom_site(tab)?;
        let site = site.ok_or(Error::NotAWebPage)?;
        let sites = self.zoom.sites_mut(private);
        let before = sites.get(&site);
        let zoom = step(before);
        sites.set(&site, zoom)?;
        // An engine that cannot zoom pages: keep nothing the user can't see.
        if let Err(e) = self.sync_zoom(tab) {
            let sites = self.zoom.sites_mut(private);
            sites.set(&site, before)?;
            return Err(e.into());
        }
        self.apply_site_zoom(&site, private);
        Ok(zoom)
    }

    /// Give every live tab its site's zoom, after zoom was forgotten.
    pub(crate) fn sync_all_zoom(&mut self) {
        let tabs: Vec<TabId> = self.state.tabs().iter().map(|t| t.id).collect();
        for tab in tabs {
            // Best effort: the next page tries again.
            let _ = self.sync_zoom(tab);
        }
    }

    /// Set the site's zoom on every live tab of the same kind showing it.
    fn apply_site_zoom(&mut self, site: &str, private: bool) {
        let tabs: Vec<TabId> = self
            .state
            .tabs()
            .iter()
            .filter(|t| {
                t.private == private
                    && !t.discarded
                    && t.url.as_deref().and_then(site_host).as_deref() == Some(site)
            })
            .map(|t| t.id)
            .collect();
        for tab in tabs {
            // Best effort: the next change or load tries again.
            let _ = self.sync_zoom(tab);
        }
    }

    /// Give the tab's view the zoom of the site it shows, if it differs.
    /// A failure leaves the view as it was.
    pub(crate) fn sync_zoom(&mut self, tab: TabId) -> Result<(), pb_ports::PortError> {
        let Some(t) = self.state.tab(tab) else {
            return Ok(());
        };
        if t.discarded
            || (self.zoom.sites(t.private).is_empty() && !self.zoom.applied.contains_key(&tab))
        {
            // Nothing zoomed and the view is at 100%: skip the URL parse.
            return Ok(());
        }
        let want = t
            .url
            .as_deref()
            .and_then(site_host)
            .map_or(DEFAULT_ZOOM, |s| self.zoom.sites(t.private).get(&s));
        let have = self.zoom.applied.get(&tab).copied().unwrap_or(DEFAULT_ZOOM);
        if want == have {
            return Ok(());
        }
        self.engine.set_zoom(tab, want)?;
        if want == DEFAULT_ZOOM {
            self.zoom.applied.remove(&tab);
        } else {
            self.zoom.applied.insert(tab, want);
        }
        Ok(())
    }
}
