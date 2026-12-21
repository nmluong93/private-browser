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

impl PrivacyPolicy {
    /// Whether `self` turns off a protection that `other` has on. Shells
    /// ask the user before applying a weaker policy they did not choose
    /// themselves (an imported file, a sync).
    pub fn is_weaker_than(&self, other: &PrivacyPolicy) -> bool {
        (other.https_only && !self.https_only)
            || (other.block_third_party_cookies && !self.block_third_party_cookies)
            || (other.send_gpc && !self.send_gpc)
            || (other.strip_tracking_params && !self.strip_tracking_params)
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

    #[test]
    fn turning_any_protection_off_is_weaker() {
        let strict = PrivacyPolicy::default();
        let lax = PrivacyPolicy {
            send_gpc: false,
            ..strict
        };
        assert!(lax.is_weaker_than(&strict));
        assert!(!strict.is_weaker_than(&lax));
        let other_engine = PrivacyPolicy {
            search_engine: SearchEngine::Mojeek,
            ..strict
        };
        assert!(!other_engine.is_weaker_than(&strict));
    }
}
