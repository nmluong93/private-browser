//! "Forget this site": erase what the browser knows about one site
//! without a full Burn (ADR 0020).

use pb_privacy::site_host;

use crate::{Core, Error};

/// What the shell does after [`Core::forget_site`], on its background
/// queue.
#[derive(Clone, PartialEq, Eq)]
pub struct ForgetPlan {
    /// Call `DataStore::forget_site` with this site.
    pub site: String,
    /// Write [`Core::export_settings`] again: remembered permissions for
    /// the site were removed.
    pub save_settings: bool,
}

// The site is user data: Debug output leaves it out.
impl std::fmt::Debug for ForgetPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ForgetPlan(save_settings: {})", self.save_settings)
    }
}

/// `host` (a [`site_host`]) is `site` or one of its subdomains.
pub(crate) fn on_site(host: &str, site: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|rest| rest.ends_with('.'))
}

impl Core {
    /// Forget the site of `page_url` (the site and its subdomains): the
    /// engine deletes its cookies, caches and storage, then the core drops
    /// its remembered permissions (saved and private), plain-HTTP
    /// allowances, closed tabs that undo could reopen, and history not yet
    /// written. The shell then follows the [`ForgetPlan`]: history in the
    /// store, and the settings file.
    ///
    /// Open tabs on the site stay open (and may store new data); bookmarks
    /// and the user's shields choice for the site are kept, as they are
    /// choices, not traces. If the engine fails, nothing changes.
    pub fn forget_site(&mut self, page_url: &str) -> Result<ForgetPlan, Error> {
        let site = site_host(page_url).ok_or(Error::NotAWebPage)?;
        self.engine.clear_site_data(&site)?;
        let picks = |host: &str| on_site(host, &site);
        let save_settings = self.permissions.forget_sites(picks);
        self.https.forget_sites(picks);
        let url_on_site = |url: &str| site_host(url).is_some_and(|h| on_site(&h, &site));
        self.state.forget_closed_tabs(url_on_site);
        self.history.retain(|u| !url_on_site(&u.url));
        Ok(ForgetPlan {
            site,
            save_settings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_covers_its_subdomains_only() {
        assert!(on_site("a.example", "a.example"));
        assert!(on_site("b.a.example", "a.example"));
        assert!(!on_site("ba.example", "a.example"));
        assert!(!on_site("example", "a.example"));
    }
}
