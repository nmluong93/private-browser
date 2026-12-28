//! Property tests: address-bar input and engine-reported URLs are untrusted.

#![allow(clippy::unwrap_used)]

use pb_privacy::{
    AddressInput, MAX_PAGE_URL_BYTES, PrivacyPolicy, interpret_input, validate_page_url,
};
use proptest::prelude::*;

fn web_url(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whatever is typed, the result is an http(s) URL or an error: no
    /// script, file or data URL can come out of the address bar.
    #[test]
    fn address_bar_only_ever_yields_web_urls(input in ".{0,200}") {
        if let Ok(out) = interpret_input(&input, &PrivacyPolicy::default()) {
            prop_assert!(out.url().starts_with("https://"), "{:?}", out);
        }
    }

    #[test]
    fn address_bar_handles_url_shaped_noise(
        scheme in prop_oneof![Just(""), Just("http://"), Just("https://"), Just("JavaScript:"), Just("data:"), Just("x:")],
        rest in "[a-zA-Z0-9.:/?#@%\\[\\]-]{0,80}",
    ) {
        let input = format!("{scheme}{rest}");
        if let Ok(out) = interpret_input(&input, &PrivacyPolicy::default()) {
            prop_assert!(web_url(out.url()));
            if scheme.eq_ignore_ascii_case("javascript:") || scheme == "data:" {
                prop_assert!(matches!(out, AddressInput::Search(_)) || !out.url().contains("javascript"));
            }
        }
    }

    #[test]
    fn plain_words_are_always_searched(words in prop::collection::vec("[a-z]{1,10}", 2..6)) {
        let input = words.join(" ");
        let out = interpret_input(&input, &PrivacyPolicy::default()).unwrap();
        prop_assert!(matches!(out, AddressInput::Search(_)));
    }

    #[test]
    fn engine_urls_are_web_urls_within_bounds(input in ".{0,300}") {
        if let Some(url) = validate_page_url(&input) {
            prop_assert!(web_url(&url));
            prop_assert!(url.len() <= MAX_PAGE_URL_BYTES);
        }
    }
}
