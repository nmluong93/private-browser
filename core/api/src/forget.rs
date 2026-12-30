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

/// The site `forget_site` covers for `page_url`: its [`site_host`],
/// unless that is a known public suffix (`www.co.uk` would give `co.uk`,
/// covering every site under it). Then the full host, if dropping `www.`
/// made it one; `None` if the page's own host is a public suffix.
fn site_to_forget(page_url: &str) -> Option<String> {
    let site = site_host(page_url)?;
    if !is_public_suffix(&site) {
        return Some(site);
    }
    let full = format!("www.{site}");
    // Normalised URLs put the host right after `://` (no user info on
    // web pages the core shows; one with it is refused, the safe side).
    let had_www = pb_privacy::validate_page_url(page_url)
        .and_then(|u| u.split_once("://").map(|(_, r)| r.to_ascii_lowercase()))
        .is_some_and(|r| r.starts_with(&full));
    (had_www && !is_public_suffix(&full)).then_some(full)
}

fn is_public_suffix(host: &str) -> bool {
    psl::suffix(host.as_bytes())
        .is_some_and(|s| s.is_known() && s.trim().as_bytes() == host.as_bytes())
}

/// The registrable domain (`example.co.uk`) that contains `site`, for
/// engines that clear website data by registrable domain only. A host
/// without one (an IP address, `localhost`, a public suffix) is returned
/// unchanged.
pub fn registrable_domain(site: &str) -> String {
    let host = site.trim_end_matches('.').to_ascii_lowercase();
    let is_ip = host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok();
    if is_ip {
        return host;
    }
    psl::domain_str(&host).map_or_else(|| host.clone(), str::to_owned)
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
        let site = site_to_forget(page_url).ok_or(Error::NotAWebPage)?;
        self.engine.clear_site_data(&site)?;
        let picks = |host: &str| on_site(host, &site);
        let save_settings = self.permissions.forget_sites(picks);
        let save_settings = self.zoom.forget_sites(picks) || save_settings;
        // Open tabs on the site go back to 100%.
        self.sync_all_zoom();
        self.https.forget_sites(picks);
        self.guard.forget_sites(picks);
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
    fn the_registrable_domain_never_covers_a_whole_public_suffix() {
        for (site, expected) in [
            ("a.b.example.co.uk", "example.co.uk"),
            ("Example.org.", "example.org"),
            ("me.github.io", "me.github.io"),
            ("co.uk", "co.uk"),
            ("localhost", "localhost"),
            ("192.168.1.20", "192.168.1.20"),
            ("[::1]", "[::1]"),
        ] {
            assert_eq!(registrable_domain(site), expected);
        }
    }

    #[test]
    fn regression_forget_never_covers_a_public_suffix() {
        assert_eq!(
            site_to_forget("https://www.bbc.co.uk/a").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(
            site_to_forget("https://www.co.uk/").as_deref(),
            Some("www.co.uk")
        );
        assert_eq!(
            site_to_forget("https://www.com/").as_deref(),
            Some("www.com")
        );
        assert_eq!(site_to_forget("https://co.uk/"), None);
        assert_eq!(site_to_forget("https://github.io/"), None);
        assert_eq!(
            site_to_forget("https://me.github.io/").as_deref(),
            Some("me.github.io")
        );
        assert_eq!(
            site_to_forget("http://localhost:8080/").as_deref(),
            Some("localhost")
        );
    }

    #[test]
    fn a_site_covers_its_subdomains_only() {
        assert!(on_site("a.example", "a.example"));
        assert!(on_site("b.a.example", "a.example"));
        assert!(!on_site("ba.example", "a.example"));
        assert!(!on_site("example", "a.example"));
    }
}
