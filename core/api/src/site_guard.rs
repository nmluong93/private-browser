//! Warnings about known phishing and malware sites (ADR 0032).

use std::collections::VecDeque;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use pb_privacy::site_host;
use pb_shields::DangerousSites;

use crate::Error;

/// Most dangerous sites the user can open anyway in one session; the oldest
/// choice is forgotten first.
pub const MAX_OPENED_SITES: usize = 64;

#[derive(Default)]
struct Inner {
    sites: Option<DangerousSites>,
    /// Hosts the user opened anyway, and whether in a private tab. Oldest
    /// first. Memory only.
    opened: VecDeque<(String, bool)>,
}

/// Says which pages must not load without a warning. Every clone shares the
/// same list and choices, and none of them waits for the core, so an engine
/// callback can ask at any time.
///
/// The list is on the device and asking sends nothing anywhere.
#[derive(Clone, Default)]
pub struct SiteGuard {
    inner: Arc<RwLock<Inner>>,
}

impl SiteGuard {
    /// Use this list from now on (see [`DangerousSites::parse`]). Takes a
    /// few milliseconds; run it off the UI thread, before the first page
    /// loads. On error the list in use stays.
    pub fn load(&self, list: &[u8]) -> Result<(), Error> {
        let sites = DangerousSites::parse(list)?;
        self.write().sites = Some(sites);
        Ok(())
    }

    /// Whether to refuse loading `url` in a tab that is `private` or not,
    /// and report [`LoadError::DangerousSite`](pb_ports::LoadError). False
    /// for every page until a list is loaded.
    pub fn refuses(&self, url: &str, private: bool) -> bool {
        let inner = self.read();
        let Some(sites) = &inner.sites else {
            return false;
        };
        // Cuts `www.`, as the list does.
        let Some(host) = site_host(url) else {
            return false;
        };
        sites.contains(&host)
            && !inner
                .opened
                .iter()
                .any(|(h, p)| *p == private && *h == host)
    }

    /// The user opens `host` anyway. Returns whether it was newly added.
    pub(crate) fn open(&self, host: String, private: bool) -> bool {
        let mut inner = self.write();
        if inner
            .opened
            .iter()
            .any(|(h, p)| *p == private && *h == host)
        {
            return false;
        }
        if inner.opened.len() == MAX_OPENED_SITES {
            inner.opened.pop_front();
        }
        inner.opened.push_back((host, private));
        true
    }

    /// Take back [`open`](Self::open).
    pub(crate) fn close(&self, host: &str, private: bool) {
        self.write()
            .opened
            .retain(|(h, p)| !(*p == private && h == host));
    }

    /// The private session ended.
    pub(crate) fn forget_private(&self) {
        self.write().opened.retain(|(_, private)| !private);
    }

    /// "Forget this site".
    pub(crate) fn forget_sites(&self, on_site: impl Fn(&str) -> bool) {
        self.write().opened.retain(|(h, _)| !on_site(h));
    }

    /// Burn. The list stays.
    pub(crate) fn forget_opened(&self) {
        self.write().opened = VecDeque::new();
    }

    // Values are replaced whole, so a panic elsewhere leaves nothing half
    // written.
    fn read(&self) -> RwLockReadGuard<'_, Inner> {
        self.inner.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Inner> {
        self.inner.write().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_sites_are_bounded_and_oldest_go_first() {
        let guard = SiteGuard::default();
        for i in 0..=MAX_OPENED_SITES {
            assert!(guard.open(format!("s{i}.test"), false));
        }
        assert!(!guard.open(format!("s{MAX_OPENED_SITES}.test"), false));
        let inner = guard.read();
        assert_eq!(inner.opened.len(), MAX_OPENED_SITES);
        assert_eq!(inner.opened[0].0, "s1.test");
    }
}
