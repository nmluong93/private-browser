use std::sync::{Arc, PoisonError, RwLock};

use crate::{Decision, Matcher, Overlay, PageCosmetics, RequestInfo, SiteExceptions, Tap};

#[derive(Default)]
struct Rules {
    matcher: Option<Arc<Matcher>>,
    exceptions: Arc<SiteExceptions>,
}

/// A handle to the current [`Matcher`] and per-site exceptions that stays
/// valid across updates: every clone sees what was installed most recently.
///
/// A network thread keeps one handle and calls [`decide`](Self::decide) for
/// each request; the core swaps in new rules with
/// [`replace`](Self::replace) and new exceptions with
/// [`set_exceptions`](Self::set_exceptions). Deciding takes a read lock
/// only, so requests on many threads never wait on each other.
#[derive(Clone, Default)]
pub struct SharedMatcher {
    current: Arc<RwLock<Rules>>,
}

impl SharedMatcher {
    /// Decide one request with the current rules. Allows everything until
    /// rules are installed, and on pages of sites with shields turned off.
    pub fn decide(&self, request: &RequestInfo) -> Decision {
        // Recover from poisoning: values are whole `Arc` swaps, never
        // half-written.
        let current = self.current.read().unwrap_or_else(PoisonError::into_inner);
        let Some(matcher) = current.matcher.as_deref() else {
            return Decision::Allow;
        };
        if current.exceptions.covers_url(request.source_url()) {
            return Decision::Allow;
        }
        matcher.decide(request)
    }

    /// Hiding CSS for the page at `page_url` (see
    /// [`Matcher::page_cosmetics`]). Empty until rules are installed and on
    /// sites with shields turned off.
    pub fn page_cosmetics(&self, page_url: &str) -> PageCosmetics {
        let current = self.current.read().unwrap_or_else(PoisonError::into_inner);
        match current.matcher.as_deref() {
            Some(m) if !current.exceptions.covers_url(page_url) => m.page_cosmetics(page_url),
            _ => PageCosmetics::default(),
        }
    }

    /// Generic hiding CSS for the names found on a page (see
    /// [`Matcher::generic_cosmetics`]). `page` must come from
    /// [`page_cosmetics`](Self::page_cosmetics) for the same page.
    pub fn generic_cosmetics(
        &self,
        page_url: &str,
        page: &PageCosmetics,
        classes: &[String],
        ids: &[String],
    ) -> String {
        let current = self.current.read().unwrap_or_else(PoisonError::into_inner);
        match current.matcher.as_deref() {
            Some(m) if !current.exceptions.covers_url(page_url) => {
                m.generic_cosmetics(page, classes, ids)
            }
            _ => String::new(),
        }
    }

    /// Whether the page at `page_url` may not open `url` in a new tab after
    /// `tap` ([`Tap::refuses_tab`]). Asks no filter list: ask
    /// [`decide`](Self::decide) too.
    pub fn refuses_tab(&self, url: &str, page_url: &str, tap: &Tap) -> bool {
        self.active_on(page_url) && tap.refuses_tab(url, page_url)
    }

    /// Whether the page at `page_url` may not go to `url` itself after `tap`
    /// ([`Tap::refuses_leaving`]).
    pub fn refuses_leaving(&self, url: &str, page_url: &str, tap: &Tap) -> bool {
        self.active_on(page_url) && tap.refuses_leaving(url, page_url)
    }

    /// Whether to hide `overlay` on the page at `page_url`
    /// ([`Overlay::is_ad`]).
    pub fn is_ad_overlay(&self, page_url: &str, overlay: &Overlay) -> bool {
        self.active_on(page_url) && overlay.is_ad(page_url)
    }

    /// Rules are installed, and shields are on for this page's site.
    fn active_on(&self, page_url: &str) -> bool {
        let current = self.current.read().unwrap_or_else(PoisonError::into_inner);
        current.matcher.is_some() && !current.exceptions.covers_url(page_url)
    }

    /// Whether rules are installed.
    pub fn is_loaded(&self) -> bool {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .matcher
            .is_some()
    }

    /// Make `matcher` the current rules for every handle. The old matcher
    /// is freed once no request is using it.
    pub fn replace(&self, matcher: Matcher) {
        // Build outside the lock; hold the write lock only for the swap.
        let new = Some(Arc::new(matcher));
        let old = std::mem::replace(&mut self.write().matcher, new);
        drop(old);
    }

    /// Drop the current rules: every handle allows everything and hides
    /// nothing until the next [`replace`](Self::replace).
    pub fn clear(&self) {
        let old = self.write().matcher.take();
        drop(old);
    }

    /// Make `exceptions` the current per-site exceptions for every handle.
    pub fn set_exceptions(&self, exceptions: SiteExceptions) {
        let new = Arc::new(exceptions);
        let old = std::mem::replace(&mut self.write().exceptions, new);
        drop(old);
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Rules> {
        self.current.write().unwrap_or_else(PoisonError::into_inner)
    }
}

impl std::fmt::Debug for SharedMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedMatcher")
            .field("loaded", &self.is_loaded())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FilterList, ResourceType};

    fn matcher(rules: &str) -> Matcher {
        Matcher::new(vec![FilterList::new(rules).unwrap()]).unwrap()
    }

    fn ad() -> RequestInfo {
        RequestInfo::new(
            "https://ads.example/a.js",
            "https://news.example/",
            ResourceType::Script,
        )
    }

    #[test]
    fn allows_everything_until_rules_are_installed() {
        let shared = SharedMatcher::default();
        assert!(!shared.is_loaded());
        assert_eq!(shared.decide(&ad()), Decision::Allow);
    }

    #[test]
    fn a_handle_taken_before_an_update_sees_the_new_rules() {
        let shared = SharedMatcher::default();
        let network_thread_copy = shared.clone();
        shared.replace(matcher("||ads.example^"));
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Block);
        shared.replace(matcher("||tracker.example^"));
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Allow);
    }

    #[test]
    fn handles_work_across_threads() {
        let shared = SharedMatcher::default();
        shared.replace(matcher("||ads.example^"));
        let copy = shared.clone();
        let d = std::thread::spawn(move || copy.decide(&ad()))
            .join()
            .unwrap();
        assert_eq!(d, Decision::Block);
    }

    #[test]
    fn cosmetics_are_empty_before_rules_and_on_excepted_sites() {
        let shared = SharedMatcher::default();
        let url = "https://news.example/";
        assert!(shared.page_cosmetics(url).hide_css.is_empty());
        shared.replace(matcher("news.example##.promo\n##.ad\n"));
        let page = shared.page_cosmetics(url);
        assert!(!page.hide_css.is_empty());
        assert!(
            !shared
                .generic_cosmetics(url, &page, &["ad".into()], &[])
                .is_empty()
        );
        let mut off = SiteExceptions::new();
        off.insert("news.example").unwrap();
        shared.set_exceptions(off);
        assert!(shared.page_cosmetics(url).hide_css.is_empty());
        assert!(
            shared
                .generic_cosmetics(url, &page, &["ad".into()], &[])
                .is_empty()
        );
    }

    #[test]
    fn pages_on_excepted_sites_are_not_filtered() {
        let shared = SharedMatcher::default();
        let network_thread_copy = shared.clone();
        shared.replace(matcher("||ads.example^"));
        shared.set_exceptions(SiteExceptions::from_hosts(["news.example"]).unwrap());
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Allow);
        let elsewhere = RequestInfo::new(
            "https://ads.example/a.js",
            "https://other.example/",
            ResourceType::Script,
        );
        assert_eq!(network_thread_copy.decide(&elsewhere), Decision::Block);
        shared.set_exceptions(SiteExceptions::new());
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Block);
    }

    #[test]
    fn taps_and_overlays_are_judged_only_where_shields_are_on() {
        let shared = SharedMatcher::default();
        let (page, ad) = ("https://news.example/", "https://ads.example/");
        let tap = Tap {
            closes: true,
            ..Tap::default()
        };
        let overlay = Overlay {
            missing: 1,
            ..Overlay::default()
        };
        let all = |shared: &SharedMatcher| {
            [
                shared.refuses_tab(ad, page, &tap),
                shared.refuses_leaving(ad, page, &tap),
                shared.is_ad_overlay(page, &overlay),
                shared.page_cosmetics(page).overlays,
            ]
        };
        assert_eq!(all(&shared), [false; 4], "no rules yet");
        shared.replace(matcher("||ads.example^"));
        assert_eq!(all(&shared), [true; 4]);
        shared.set_exceptions(SiteExceptions::from_hosts(["news.example"]).unwrap());
        assert_eq!(all(&shared), [false; 4], "shields off for the site");
    }

    #[test]
    fn overlays_are_left_alone_where_a_list_turns_generic_hiding_off() {
        let m = matcher("@@||news.example^$generichide");
        assert!(!m.page_cosmetics("https://news.example/").overlays);
        assert!(m.page_cosmetics("https://other.example/").overlays);
    }

    #[test]
    fn debug_output_shows_no_rules() {
        let shared = SharedMatcher::default();
        shared.replace(matcher("||ads.example^"));
        let shown = format!("{shared:?}");
        assert!(!shown.contains("ads"), "{shown}");
    }
}
