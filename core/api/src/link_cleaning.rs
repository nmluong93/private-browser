//! Cleaning page addresses with the filter lists' `$removeparam` rules
//! (ADR 0017), on top of the built-in link cleaning in `pb-privacy`.

use pb_privacy::clean_url;

use crate::Core;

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

    /// The address to load instead of `url`, when tracking parameters
    /// should come off it: built-in ones and those the filter lists
    /// name. `source_url` is the page the navigation starts from (empty
    /// when none). `None` when nothing changes, so the shell lets the
    /// navigation go on.
    ///
    /// For navigations the core did not start (a link the user tapped, a
    /// redirect): shells call it from the engine's navigation callback for
    /// main-frame loads, and on `Some` cancel the navigation and load the
    /// clean address in the same tab. Fast (microseconds), no I/O.
    pub fn clean_link(&self, url: &str, source_url: &str) -> Option<String> {
        if !self.policy.strip_tracking_params
            || !(url.starts_with("https://") || url.starts_with("http://"))
        {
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
        (clean != url).then_some(clean)
    }
}
