use crate::{HistoryRetention, SearchEngine, TabRetention};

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
    /// Engine for address-bar searches. The default does not profile users;
    /// Google is the user's own choice (ADR 0035).
    pub search_engine: SearchEngine,
    /// Use the cookie-banner filter lists: hide consent pop-ups and block
    /// the scripts that show them, without accepting anything.
    pub hide_cookie_banners: bool,
    /// Add per-site, per-session noise to values pages use to fingerprint
    /// the device (canvas, audio, WebGL, CPU count). See ADR 0009.
    pub block_fingerprinting: bool,
    /// Burn (website data, tabs, history) every time the app exits, and on
    /// the next launch if an exit was missed. Bookmarks and settings stay.
    /// Off by default (ADR 0008): it trades away history and session
    /// restore, which private tabs already offer per tab.
    pub clear_on_exit: bool,
    /// How long history keeps a page before removing it. 90 days by
    /// default (ADR 0011): long enough for address-bar suggestions to
    /// learn, short enough that old browsing does not pile up.
    pub history_retention: HistoryRetention,
    /// Close normal tabs left unused this long (ADR 0024). Off by
    /// default; not a privacy setting, so it never makes a policy weaker.
    pub close_inactive_tabs: TabRetention,
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            https_only: true,
            block_third_party_cookies: true,
            send_gpc: true,
            strip_tracking_params: true,
            search_engine: SearchEngine::DuckDuckGo,
            hide_cookie_banners: true,
            block_fingerprinting: true,
            clear_on_exit: false,
            history_retention: HistoryRetention::ThreeMonths,
            close_inactive_tabs: TabRetention::Never,
        }
    }
}

impl PrivacyPolicy {
    /// Whether `self` turns off a protection that `other` has on, or moves
    /// searches to an engine that may profile the user. Shells
    /// ask the user before applying a weaker policy they did not choose
    /// themselves (an imported file, a sync).
    pub fn is_weaker_than(&self, other: &PrivacyPolicy) -> bool {
        (other.https_only && !self.https_only)
            || (other.block_third_party_cookies && !self.block_third_party_cookies)
            || (other.send_gpc && !self.send_gpc)
            || (other.strip_tracking_params && !self.strip_tracking_params)
            || (other.hide_cookie_banners && !self.hide_cookie_banners)
            || (other.block_fingerprinting && !self.block_fingerprinting)
            || (other.clear_on_exit && !self.clear_on_exit)
            || (self.search_engine.may_profile() && !other.search_engine.may_profile())
            || self.history_retention > other.history_retention
    }

    /// Whether moving from `current` to `self` keeps history for less
    /// time, so the next expiry deletes pages for good. Shells confirm
    /// that with the user first (UX rule 6), whether the user picked it or
    /// it came from an imported file.
    pub fn shortens_history_retention(&self, current: &PrivacyPolicy) -> bool {
        self.history_retention < current.history_retention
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
        assert!(p.hide_cookie_banners);
        // The exceptions, decided in ADR 0008 and ADR 0011.
        assert!(!p.clear_on_exit);
        assert_eq!(p.history_retention, HistoryRetention::ThreeMonths);
    }

    #[test]
    fn keeping_history_longer_is_weaker_and_shorter_is_not() {
        let base = PrivacyPolicy::default();
        let longer = PrivacyPolicy {
            history_retention: HistoryRetention::Forever,
            ..base
        };
        let shorter = PrivacyPolicy {
            history_retention: HistoryRetention::OneWeek,
            ..base
        };
        assert!(longer.is_weaker_than(&base));
        assert!(!shorter.is_weaker_than(&base));
        assert!(base.is_weaker_than(&shorter));
        assert!(shorter.shortens_history_retention(&base));
        assert!(!longer.shortens_history_retention(&base));
        assert!(!base.shortens_history_retention(&base));
    }

    #[test]
    fn turning_off_cookie_banner_hiding_or_clear_on_exit_is_weaker() {
        let on = PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        };
        assert!(PrivacyPolicy::default().is_weaker_than(&on));
        assert!(!on.is_weaker_than(&PrivacyPolicy::default()));
        let banners_off = PrivacyPolicy {
            hide_cookie_banners: false,
            ..PrivacyPolicy::default()
        };
        assert!(banners_off.is_weaker_than(&PrivacyPolicy::default()));
    }

    #[test]
    fn turning_off_fingerprinting_protection_is_weaker() {
        let off = PrivacyPolicy {
            block_fingerprinting: false,
            ..PrivacyPolicy::default()
        };
        assert!(off.is_weaker_than(&PrivacyPolicy::default()));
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

    #[test]
    fn moving_searches_to_google_is_weaker_and_moving_away_is_not() {
        let private = PrivacyPolicy::default();
        let google = PrivacyPolicy {
            search_engine: SearchEngine::Google,
            ..private
        };
        assert!(google.is_weaker_than(&private));
        assert!(!private.is_weaker_than(&google));
        assert!(!google.is_weaker_than(&google));
    }
}
