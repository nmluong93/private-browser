//! Cleaning page addresses with the filter lists' `$removeparam` rules
//! (ADR 0017), on top of the built-in link cleaning in `pb-privacy`.

use pb_ports::TabId;
use pb_privacy::clean_url;
use pb_shields::MAX_URL_BYTES;

use crate::Core;

/// Most tabs with a clean address pending (the oldest is forgotten).
pub(crate) const MAX_CLEANED_LINKS: usize = 16;

impl Core {
    /// `url` without the parameters the installed lists remove, when
    /// tracking-parameter stripping is on and shields are on for the
    /// page's site. Rewrites only the query, so the result stays as valid
    /// as `url`.
    pub(crate) fn clean_params(&self, url: String, source_url: &str) -> String {
        if !self.policy.strip_tracking_params || self.exceptions.covers_url(&url) {
            return url;
        }
        match self
            .param_rules
            .as_ref()
            .and_then(|r| r.clean(&url, source_url))
        {
            Some(clean) => clean,
            None => url,
        }
    }

    /// The address to load instead of `url` in `tab`, when tracking
    /// parameters should come off it: built-in ones and those the filter
    /// lists name. `source_url` is the page the navigation starts from
    /// (empty when none). `None` when nothing changes, so the shell lets
    /// the navigation go on.
    ///
    /// For main-frame GET navigations the core did not start: a link the
    /// user tapped, or a redirect. Not for form submissions (the body
    /// would be lost), back or forward, or reload. On `Some`, the shell
    /// cancels the navigation and dispatches [`Command::NavigateFromPage`] for the
    /// clean address in the same tab.
    ///
    /// A site that answers the clean address by redirecting back to an
    /// address with the parameters (even a fresh value each time) is let
    /// through, so cleaning never loops: until that load finishes, the
    /// core remembers the clean address it sent the tab to, and does not
    /// clean towards it again. Memory only, one address per tab. A page
    /// that sends itself to a tracked form of its own address is let
    /// through too. Shells must not report the navigation they cancelled
    /// as `LoadFinished` or `LoadFailed`: that would end the wait early. Fast
    /// (microseconds), no I/O. Addresses over [`MAX_URL_BYTES`] are left
    /// alone.
    ///
    /// [`Command::NavigateFromPage`]: pb_state::Command::NavigateFromPage
    pub fn clean_link(&mut self, tab: TabId, url: &str, source_url: &str) -> Option<String> {
        if !self.policy.strip_tracking_params || url.len() > MAX_URL_BYTES || !is_web(url) {
            return None;
        }
        let built_in = clean_url(url).ok()?;
        // Compare like with like: only a removed parameter counts as a
        // change, not the parser's normal form of the same address.
        let base = if built_in.removed > 0 {
            built_in.url
        } else {
            url.to_owned()
        };
        let clean = self.clean_params(base, source_url);
        // A page navigating to a tracked form of itself (a script adding a
        // parameter after it loaded) would loop: let it.
        if clean == url || clean == source_url {
            return None;
        }
        if let Some(i) = self.cleaned_links.iter().position(|(t, _)| *t == tab) {
            let (_, pending) = self.cleaned_links.remove(i)?;
            if pending == clean {
                // The site sent the tab back with the parameters: let it.
                return None;
            }
        }
        if self.cleaned_links.len() >= MAX_CLEANED_LINKS {
            self.cleaned_links.pop_front();
        }
        self.cleaned_links.push_back((tab, clean.clone()));
        Some(clean)
    }

    /// The tab finished (or failed) a load, or the user started another
    /// navigation in it: a later link to the same address is cleaned
    /// again.
    pub(crate) fn end_link_cleaning(&mut self, tab: TabId, unless_to: Option<&str>) {
        if let Some(i) = self.cleaned_links.iter().position(|(t, _)| *t == tab)
            && unless_to != Some(self.cleaned_links[i].1.as_str())
        {
            self.cleaned_links.remove(i);
        }
    }
}

fn is_web(url: &str) -> bool {
    let has = |p: &str| {
        url.get(..p.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(p))
    };
    has("https://") || has("http://")
}
