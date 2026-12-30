//! Taps that are turned against the user, and ads that cover the page.
//!
//! Filter lists know ads by address. Many pages show an ad window of their
//! own instead: it covers the text, its close button is part of the ad's
//! link, and any tap opens another site. These rules look at what happens
//! rather than at addresses (ADR 0034).
//!
//! Everything here comes from the page and is untrusted. A wrong answer
//! only hides an element or asks the user once more; it never opens
//! anything.

use std::fmt;

use adblock::request::Request;

use crate::matcher::truncate;

/// Most letters of its own that an ad window has. Notices, forms and
/// articles say more.
const MAX_AD_LETTERS: u32 = 60;

/// The user's last tap on a page, seen before the page could react to it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Tap {
    /// Address of the link the user tapped, if it was one.
    pub link: Option<String>,
    /// The user tapped something that closes a window ("×", "Close").
    pub closes: bool,
    /// The page already tried to open a tab because of this tap.
    pub opened: bool,
}

// Never print where the user went.
impl fmt::Debug for Tap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tap")
            .field("on_link", &self.link.is_some())
            .field("closes", &self.closes)
            .field("opened", &self.opened)
            .finish()
    }
}

impl Tap {
    /// Whether the page at `page` may not open `url` in a new tab after this
    /// tap. It may when the tap was on a link to that site, or when the tab
    /// is of the page's own site; a tap that closes something opens nothing.
    pub fn refuses_tab(&self, url: &str, page: &str) -> bool {
        self.closes || !(same_site(url, page) || self.leads_to(url))
    }

    /// Whether the page at `page` may not go to `url` itself after this tap.
    ///
    /// Pages do this for good reasons (sign-in, checkout), so only two cases
    /// count: the user was closing something, or the page has already tried
    /// a new tab, and now uses the tap a second time.
    pub fn refuses_leaving(&self, url: &str, page: &str) -> bool {
        (self.closes || self.opened)
            && !same_site(url, page)
            && (self.closes || !self.leads_to(url))
    }

    fn leads_to(&self, url: &str) -> bool {
        self.link.as_deref().is_some_and(|l| same_site(url, l))
    }
}

/// What the content script found in an element that covers part of the page.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Overlay {
    /// Letters of visible text, close buttons left out.
    pub letters: u32,
    /// It holds something to use: a field, a button, a video, a frame.
    pub usable: bool,
    /// Pictures and frames in it that were blocked or did not load.
    pub missing: u32,
    /// For each picture it shows, the address it links to, if any.
    pub pictures: Vec<Option<String>>,
    /// Addresses of the links in it.
    pub links: Vec<String>,
    /// It came right after a tap, so the user may have asked for it.
    pub after_tap: bool,
    /// An ad window was hidden on this page just before: this may be the
    /// shade behind it.
    pub after_ad: bool,
}

// Links name what the user looks at.
impl fmt::Debug for Overlay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Overlay")
            .field("letters", &self.letters)
            .field("usable", &self.usable)
            .field("missing", &self.missing)
            .field("pictures", &self.pictures.len())
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}

impl Overlay {
    /// Whether this covers the page at `page` with an ad, or with what is
    /// left of one.
    pub fn is_ad(&self, page: &str) -> bool {
        if self.usable || self.letters > MAX_AD_LETTERS {
            return false;
        }
        let leads_away = |link: &String| !same_site(link, page);
        if self.pictures.is_empty() {
            let shade = self.links.is_empty() && self.letters == 0 && self.after_ad;
            // An empty frame around an ad, or an invisible link over the page.
            // Links to the page's own site alone make a menu.
            let empty = self.missing > 0 && (self.links.is_empty() || self.away(page));
            return empty || shade || (self.letters == 0 && self.away(page));
        }
        // Only pictures that all lead to another site, and nobody asked.
        !self.after_tap
            && self
                .pictures
                .iter()
                .all(|link| link.as_ref().is_some_and(leads_away))
    }

    fn away(&self, page: &str) -> bool {
        self.links.iter().any(|link| !same_site(link, page))
    }
}

/// Whether two addresses are of one site (registrable domain). Addresses
/// that are not for the web lead nowhere else, so they count as the same.
fn same_site(url: &str, other: &str) -> bool {
    Request::new(truncate(url), truncate(other), "document", "GET")
        .map_or(true, |r| !r.is_third_party)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://film.example/watch";
    const AD: &str = "https://bet.test/?ref=1";

    fn tap(link: Option<&str>) -> Tap {
        Tap {
            link: link.map(Into::into),
            ..Tap::default()
        }
    }

    fn closing(link: Option<&str>) -> Tap {
        Tap {
            closes: true,
            ..tap(link)
        }
    }

    #[test]
    fn a_link_opens_its_own_site_in_a_new_tab() {
        let on_link = tap(Some("https://news.test/story"));
        assert!(!on_link.refuses_tab("https://news.test/story", PAGE));
        assert!(!on_link.refuses_tab("https://www.news.test/other", PAGE));
        assert!(on_link.refuses_tab(AD, PAGE), "not where the link leads");
    }

    #[test]
    fn a_tap_elsewhere_opens_only_the_pages_own_site() {
        assert!(tap(None).refuses_tab(AD, PAGE));
        assert!(!tap(None).refuses_tab("https://film.example/next", PAGE));
        assert!(!tap(None).refuses_tab("https://img.film.example/1", PAGE));
    }

    #[test]
    fn sites_under_a_shared_suffix_are_different_sites() {
        assert!(tap(None).refuses_tab("https://bet.com.vn/", "https://film.com.vn/"));
        assert!(!tap(None).refuses_tab("https://m.film.com.vn/", "https://film.com.vn/"));
    }

    #[test]
    fn addresses_without_a_name_are_compared_as_they_are() {
        let page = "http://127.0.0.2:8080/a";
        assert!(!tap(None).refuses_tab("http://127.0.0.2:8080/b", page));
        assert!(tap(None).refuses_tab("http://127.0.0.3:9/", page));
    }

    #[test]
    fn closing_something_opens_nothing() {
        for link in [None, Some(AD)] {
            assert!(closing(link).refuses_tab(AD, PAGE));
            assert!(closing(link).refuses_leaving(AD, PAGE));
        }
        assert!(
            closing(None).refuses_tab("https://film.example/go?ad=1", PAGE),
            "a detour over the page's own site"
        );
        assert!(!closing(None).refuses_leaving("https://film.example/", PAGE));
    }

    #[test]
    fn a_page_may_leave_after_a_tap_unless_the_tap_was_already_used() {
        assert!(!tap(None).refuses_leaving("https://login.test/", PAGE));
        let used = Tap {
            opened: true,
            ..tap(Some("https://news.test/"))
        };
        assert!(used.refuses_leaving(AD, PAGE));
        assert!(!used.refuses_leaving("https://news.test/", PAGE));
        assert!(!used.refuses_leaving("https://film.example/2", PAGE));
    }

    fn picture(link: Option<&str>) -> Overlay {
        Overlay {
            pictures: vec![link.map(Into::into)],
            links: link.into_iter().map(Into::into).collect(),
            ..Overlay::default()
        }
    }

    #[test]
    fn regression_an_ad_window_whose_picture_was_blocked_is_an_ad() {
        let empty = Overlay {
            missing: 1,
            links: vec![AD.into()],
            letters: 12, // "Advertisement"
            ..Overlay::default()
        };
        assert!(empty.is_ad(PAGE));
        let without_link = Overlay {
            missing: 1,
            ..Overlay::default()
        };
        assert!(without_link.is_ad(PAGE));
    }

    #[test]
    fn a_picture_that_leads_to_another_site_is_an_ad_unless_asked_for() {
        assert!(picture(Some(AD)).is_ad(PAGE));
        assert!(!picture(Some("https://film.example/new")).is_ad(PAGE));
        assert!(!picture(None).is_ad(PAGE), "a photo the page shows");
        let asked = Overlay {
            after_tap: true,
            ..picture(Some(AD))
        };
        assert!(!asked.is_ad(PAGE));
        let mixed = Overlay {
            pictures: vec![Some(AD.into()), None],
            ..picture(Some(AD))
        };
        assert!(!mixed.is_ad(PAGE));
    }

    #[test]
    fn an_invisible_link_over_the_page_is_an_ad() {
        let catcher = |link: &str| Overlay {
            links: vec![link.into()],
            ..Overlay::default()
        };
        assert!(catcher(AD).is_ad(PAGE));
        assert!(!catcher("https://film.example/").is_ad(PAGE));
    }

    #[test]
    fn a_menu_with_a_picture_missing_stays() {
        let menu = Overlay {
            missing: 1,
            links: vec!["https://film.example/new".into()],
            ..Overlay::default()
        };
        assert!(!menu.is_ad(PAGE));
    }

    #[test]
    fn windows_with_something_to_read_or_use_stay() {
        let base = Overlay {
            missing: 1,
            ..picture(Some(AD))
        };
        let usable = Overlay {
            usable: true,
            ..base.clone()
        };
        let text = Overlay {
            letters: MAX_AD_LETTERS + 1,
            ..base
        };
        assert!(!usable.is_ad(PAGE));
        assert!(!text.is_ad(PAGE));
    }

    #[test]
    fn an_empty_shade_goes_only_with_its_ad() {
        assert!(!Overlay::default().is_ad(PAGE), "a page that still loads");
        let shade = Overlay {
            after_ad: true,
            ..Overlay::default()
        };
        assert!(shade.is_ad(PAGE));
    }

    #[test]
    fn addresses_that_are_not_for_the_web_never_count_as_another_site() {
        for odd in ["", "about:blank", "javascript:void(0)", "blob:x", "%%%"] {
            assert!(!tap(None).refuses_tab(odd, PAGE), "{odd}");
        }
    }

    #[test]
    fn debug_output_shows_no_addresses() {
        let shown = format!("{:?} {:?}", tap(Some(AD)), picture(Some(AD)));
        assert!(!shown.contains("bet"), "{shown}");
    }
}
