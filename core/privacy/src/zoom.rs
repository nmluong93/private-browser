//! Page zoom per site (ADR 0026): the user's chosen zoom for each site,
//! keyed by [`site_host`](crate::site_host).
//!
//! Like site permissions, the list names sites the user visited, so it is
//! bounded, never printed, and erased by Burn and "Forget this site".

use std::collections::BTreeMap;

use crate::Error;
use crate::permissions::valid_host;

/// The zoom steps, in percent, that zoom in and out move between.
pub const ZOOM_LEVELS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

/// The zoom of a site the user never zoomed.
pub const DEFAULT_ZOOM: u16 = 100;

/// Most sites with a remembered zoom.
pub const MAX_ZOOM_SITES: usize = 1024;

/// The next step up from `percent`, or the largest.
pub fn zoom_in(percent: u16) -> u16 {
    ZOOM_LEVELS
        .iter()
        .copied()
        .find(|&l| l > percent)
        .unwrap_or(ZOOM_LEVELS[ZOOM_LEVELS.len() - 1])
}

/// The next step down from `percent`, or the smallest.
pub fn zoom_out(percent: u16) -> u16 {
    ZOOM_LEVELS
        .iter()
        .rev()
        .copied()
        .find(|&l| l < percent)
        .unwrap_or(ZOOM_LEVELS[0])
}

/// Remembered zoom per site. Sites at [`DEFAULT_ZOOM`] are not stored.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SiteZoom {
    sites: BTreeMap<String, u16>,
}

// Site names are browsing data: print the count only.
impl std::fmt::Debug for SiteZoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SiteZoom({} sites)", self.sites.len())
    }
}

impl SiteZoom {
    /// No site zoomed.
    pub fn new() -> Self {
        Self::default()
    }

    /// The zoom for `site`, [`DEFAULT_ZOOM`] if none was chosen.
    pub fn get(&self, site: &str) -> u16 {
        self.sites.get(site).copied().unwrap_or(DEFAULT_ZOOM)
    }

    /// Remember `percent` for `site`. It must be one of [`ZOOM_LEVELS`];
    /// [`DEFAULT_ZOOM`] forgets the site.
    pub fn set(&mut self, site: &str, percent: u16) -> Result<(), Error> {
        if !valid_host(site) {
            return Err(Error::InvalidUrl);
        }
        if !ZOOM_LEVELS.contains(&percent) {
            return Err(Error::InvalidZoom);
        }
        if percent == DEFAULT_ZOOM {
            self.sites.remove(site);
            return Ok(());
        }
        if !self.sites.contains_key(site) && self.sites.len() >= MAX_ZOOM_SITES {
            return Err(Error::TooManySites);
        }
        self.sites.insert(site.to_owned(), percent);
        Ok(())
    }

    /// Forget the zoom for `site`.
    pub fn forget_site(&mut self, site: &str) {
        self.sites.remove(site);
    }

    /// Forget the zoom of every site `pick` chooses. Returns whether any
    /// was forgotten.
    pub fn forget_sites(&mut self, pick: impl Fn(&str) -> bool) -> bool {
        let before = self.sites.len();
        self.sites.retain(|s, _| !pick(s));
        self.sites.len() != before
    }

    /// Forget every site.
    pub fn clear(&mut self) {
        self.sites.clear();
    }

    /// No site is zoomed.
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }

    /// Zoomed sites and their zoom, sorted by site.
    pub fn iter(&self) -> impl Iterator<Item = (&str, u16)> {
        self.sites.iter().map(|(s, &z)| (s.as_str(), z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_move_between_levels_and_stop_at_the_ends() {
        assert_eq!(zoom_in(100), 110);
        assert_eq!(zoom_out(100), 90);
        assert_eq!(zoom_in(300), 300);
        assert_eq!(zoom_out(50), 50);
        // From an odd value, to the nearest step in that direction.
        assert_eq!(zoom_in(105), 110);
        assert_eq!(zoom_out(105), 100);
        assert_eq!(zoom_in(0), 50);
        assert_eq!(zoom_out(u16::MAX), 300);
    }

    #[test]
    fn the_default_zoom_is_not_stored() {
        let mut z = SiteZoom::new();
        z.set("a.test", 125).unwrap();
        assert_eq!(z.get("a.test"), 125);
        z.set("a.test", DEFAULT_ZOOM).unwrap();
        assert!(z.is_empty());
        assert_eq!(z.get("a.test"), DEFAULT_ZOOM);
    }

    #[test]
    fn bad_sites_and_levels_are_rejected() {
        let mut z = SiteZoom::new();
        assert_eq!(z.set("", 125), Err(Error::InvalidUrl));
        assert_eq!(z.set("a.test", 123), Err(Error::InvalidZoom));
        assert!(z.is_empty());
    }

    #[test]
    fn the_list_is_bounded_and_debug_hides_sites() {
        let mut z = SiteZoom::new();
        for i in 0..MAX_ZOOM_SITES {
            z.set(&format!("s{i}.test"), 125).unwrap();
        }
        assert_eq!(z.set("more.test", 125), Err(Error::TooManySites));
        // Changing a known site still works.
        z.set("s1.test", 150).unwrap();
        assert!(!format!("{z:?}").contains("s1.test"));
        assert!(z.forget_sites(|s| s.starts_with("s1")));
        assert_eq!(z.get("s1.test"), DEFAULT_ZOOM);
    }
}
