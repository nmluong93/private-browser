//! Session-only memory for the HTTPS-only fallback (ADR 0013): which tab
//! loads were upgraded from `http`, and which sites the user allowed over
//! plain HTTP.

use std::collections::{HashMap, VecDeque};

use pb_ports::{LoadError, TabId};
use pb_state::{BrowserState, Tab};

use crate::load_errors::MAX_HTTP_SITES;

/// Session-only memory for the HTTPS-only fallback. Nothing here is ever
/// saved: allowing plain HTTP lasts until the app exits, Burn, or (for
/// private tabs) the end of the private session.
#[derive(Default)]
pub(crate) struct HttpsFallback {
    /// Tabs whose current load the core upgraded from `http`, with the
    /// URL it loaded. At most one entry per open tab.
    pub(crate) upgraded: HashMap<TabId, String>,
    /// Sites (as [`site_host`]) the user chose to load over plain HTTP,
    /// and whether the choice was made in a private tab. Oldest first,
    /// at most [`MAX_HTTP_SITES`].
    pub(crate) allowed: VecDeque<(String, bool)>,
}

impl HttpsFallback {
    pub(crate) fn is_allowed(&self, host: &str, private: bool) -> bool {
        self.allowed.iter().any(|(h, p)| *p == private && h == host)
    }

    /// Returns whether the site was newly added.
    pub(crate) fn allow(&mut self, host: String, private: bool) -> bool {
        if self.is_allowed(&host, private) {
            return false;
        }
        if self.allowed.len() == MAX_HTTP_SITES {
            self.allowed.pop_front();
        }
        self.allowed.push_back((host, private));
        true
    }

    pub(crate) fn disallow(&mut self, host: &str, private: bool) {
        self.allowed.retain(|(h, p)| !(*p == private && h == host));
    }

    /// Forget what private tabs allowed (the private session ended).
    pub(crate) fn forget_private(&mut self) {
        self.allowed.retain(|(_, private)| !private);
    }

    /// Forget the plain-HTTP allowances of the sites `on_site` picks
    /// ("Forget this site"). Open tabs' upgrade records stay: they end
    /// with the load and are needed for its error page.
    pub(crate) fn forget_sites(&mut self, on_site: impl Fn(&str) -> bool) {
        self.allowed.retain(|(h, _)| !on_site(h));
    }

    /// Forget everything (Burn).
    pub(crate) fn clear(&mut self) {
        self.upgraded = HashMap::new();
        self.allowed = VecDeque::new();
    }

    /// Record which page `tab` now loads, if the core upgraded it.
    pub(crate) fn note_load(&mut self, tab: TabId, upgraded: Option<String>) {
        match upgraded {
            Some(url) => {
                self.upgraded.insert(tab, url);
            }
            // Skip hashing in the common case: nothing was upgraded.
            None if self.upgraded.is_empty() => {}
            None => {
                self.upgraded.remove(&tab);
            }
        }
    }

    /// Drop entries for tabs that are gone, so no closed tab's URL stays
    /// in memory. The map is small: only tabs whose current load was
    /// upgraded and has not finished.
    #[inline(never)] // cold: keep `dispatch` small
    pub(crate) fn prune(&mut self, state: &BrowserState) {
        if !self.upgraded.is_empty() {
            self.upgraded.retain(|id, _| state.tab(*id).is_some());
        }
    }

    /// Whether this failure means the upgraded page has no working HTTPS:
    /// the tab still loads the URL the core upgraded (no redirect
    /// answered), and the failure is one that plain HTTP might not have.
    pub(crate) fn https_unavailable(&self, tab: &Tab, error: LoadError) -> bool {
        let retryable = matches!(
            error,
            LoadError::ConnectionFailed
                | LoadError::TimedOut
                | LoadError::InsecureConnection
                | LoadError::Other
        );
        retryable
            && self
                .upgraded
                .get(&tab.id)
                .is_some_and(|url| tab.loading_url() == Some(url))
    }
}

/// Whether `url` starts with the `http:` scheme (any case).
pub(crate) fn is_http(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("http:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_sites_are_bounded_and_oldest_go_first() {
        let mut f = HttpsFallback::default();
        for i in 0..=MAX_HTTP_SITES {
            assert!(f.allow(format!("s{i}.test"), false));
        }
        assert_eq!(f.allowed.len(), MAX_HTTP_SITES);
        assert!(!f.is_allowed("s0.test", false));
        assert!(f.is_allowed(&format!("s{MAX_HTTP_SITES}.test"), false));
    }

    #[test]
    fn private_and_normal_choices_are_kept_apart() {
        let mut f = HttpsFallback::default();
        f.allow("a.test".into(), true);
        assert!(!f.is_allowed("a.test", false));
        f.allow("b.test".into(), false);
        f.forget_private();
        assert!(!f.is_allowed("a.test", true));
        assert!(f.is_allowed("b.test", false));
    }

    #[test]
    fn allowing_twice_adds_once() {
        let mut f = HttpsFallback::default();
        assert!(f.allow("a.test".into(), false));
        assert!(!f.allow("a.test".into(), false));
        assert_eq!(f.allowed.len(), 1);
    }
}
