use crate::SearchEngine;

/// Privacy settings. [`Default`] is the shipped configuration, and every
/// field defaults to the most private choice (privacy is the default state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyPolicy {
    /// Upgrade every navigation to HTTPS and warn before any HTTP fallback.
    pub https_only: bool,
    /// Block third-party cookies and partition storage per top-level site.
    pub block_third_party_cookies: bool,
    /// Send the `Sec-GPC: 1` Global Privacy Control header.
    pub send_gpc: bool,
    /// Remove known tracking parameters from URLs before loading them.
    pub strip_tracking_params: bool,
    /// Engine for address-bar searches; only non-profiling engines exist.
    pub search_engine: SearchEngine,
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            https_only: true,
            block_third_party_cookies: true,
            send_gpc: true,
            strip_tracking_params: true,
            search_engine: SearchEngine::DuckDuckGo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_most_private_choice() {
        let p = PrivacyPolicy::default();
        assert!(p.https_only);
        assert!(p.block_third_party_cookies);
        assert!(p.send_gpc);
        assert!(p.strip_tracking_params);
        assert_eq!(p.search_engine, SearchEngine::DuckDuckGo);
    }
}
