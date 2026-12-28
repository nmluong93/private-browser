//! Cleaning page addresses with the filter lists' `$removeparam` rules
//! (ADR 0017), on top of the built-in link cleaning in `pb-privacy`.

use pb_ports::TabId;
use pb_privacy::clean_url;

use crate::Core;

/// Most recently cleaned addresses remembered, over all tabs.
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
    /// cancels the navigation and dispatches [`Command::Navigate`] for the
    /// clean address in the same tab.
    ///
    /// A site that redirects back to the address with its parameters is
    /// let through the second time, so cleaning never loops: the core
    /// remembers the last few addresses it cleaned per tab, in memory
    /// only. Fast (microseconds), no I/O.
    ///
    /// [`Command::Navigate`]: pb_state::Command::Navigate
    pub fn clean_link(&mut self, tab: TabId, url: &str, source_url: &str) -> Option<String> {
        if !self.policy.strip_tracking_params || !is_web(url) {
            return None;
        }
        if let Some(i) = self
            .cleaned_links
            .iter()
            .position(|(t, u)| *t == tab && u == url)
        {
            // It came back: the site wants it. Let it through once.
            self.cleaned_links.remove(i);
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
        if clean == url {
            return None;
        }
        if self.cleaned_links.len() >= MAX_CLEANED_LINKS {
            self.cleaned_links.pop_front();
        }
        self.cleaned_links.push_back((tab, url.to_owned()));
        Some(clean)
    }
}

fn is_web(url: &str) -> bool {
    let has = |p: &str| {
        url.get(..p.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(p))
    };
    has("https://") || has("http://")
}
