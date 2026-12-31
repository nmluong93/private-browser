use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;

use crate::list::check_count;
use crate::popup::PopupRules;
use crate::{Decision, Error, FilterList, MAX_URL_BYTES, Redirects, RequestInfo, ResourceType};

/// Answers "block or allow?" for each network request, using `adblock-rust`.
///
/// Used directly by engines that can ask about every request
/// ([`BlockingStrategy::PerRequest`](crate::BlockingStrategy::PerRequest)).
/// Built once per list update, then read-only, so it is `Send + Sync`.
pub struct Matcher {
    engine: Engine,
    popups: Option<Box<PopupRules>>,
}

impl Matcher {
    /// Build a matcher from filter lists: network rules, and the cosmetic
    /// rules behind [`page_cosmetics`](Self::page_cosmetics).
    ///
    /// Takes the lists by value so their text (megabytes for EasyList) is
    /// moved into the parser instead of copied.
    pub fn new(lists: Vec<FilterList>) -> Result<Self, Error> {
        check_count(&lists)?;
        let popups = Some(Box::new(PopupRules::new(&lists)));
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::All,
            ..ParseOptions::default()
        };
        for list in lists {
            set.add_filter_list(list.into_text(), opts);
        }
        Ok(Self {
            engine: Engine::new_with_filter_set(set),
            popups,
        })
    }

    /// A matcher with only the cosmetic rules of `lists`, for engines that
    /// block network requests themselves but cannot hide elements from
    /// compiled rules (GeckoView's `declarativeNetRequest`, ADR 0019). It
    /// allows every request.
    pub fn cosmetics_only(lists: Vec<FilterList>) -> Result<Self, Error> {
        check_count(&lists)?;
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::CosmeticOnly,
            ..ParseOptions::default()
        };
        for list in lists {
            set.add_filter_list(list.into_text(), opts);
        }
        Ok(Self {
            engine: Engine::new_with_filter_set(set),
            popups: None,
        })
    }

    /// Serve these stand-ins for `$redirect=` rules (ADR 0014). Without
    /// them, such rules just block.
    ///
    /// The engine also parses `+js(...)` rules, and could now build page
    /// scripts from these resources (template-style ones included). Never
    /// expose an injected script from this engine:
    /// [`PageScripts`](crate::PageScripts) is the only safe source.
    pub fn with_redirects(mut self, redirects: Redirects) -> Self {
        self.engine.use_resources(redirects.into_inner());
        self
    }

    pub(crate) fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Decide one request.
    ///
    /// Fails open (`Allow`) for requests that are not `http(s)` or `ws(s)`
    /// (e.g. `data:`, `blob:`) and for URLs the matcher cannot parse:
    /// blocking those would break pages without stopping any tracker that
    /// loads over the network. URLs over [`MAX_URL_BYTES`] are matched on
    /// their first `MAX_URL_BYTES` bytes, so padding a URL cannot evade rules.
    pub fn decide(&self, request: &RequestInfo) -> Decision {
        let url = truncate(request.url());
        if !is_network_scheme(url) {
            return Decision::Allow;
        }
        let source = truncate(request.source_url());
        if request.resource_type() == ResourceType::Popup {
            let blocked = self.popups.as_ref().is_some_and(|p| p.blocks(url, source));
            return if blocked {
                Decision::Block
            } else {
                Decision::Allow
            };
        }
        let Ok(req) = Request::new(url, source, request.resource_type().as_adblock_str(), "GET")
        else {
            return Decision::Allow;
        };
        let result = self.engine.check_network_request(&req);
        if !result.should_block() {
            // A `redirect-rule` alone never blocks (`adblock-rust` may
            // still name a redirect for it).
            return Decision::Allow;
        }
        match result.redirect {
            Some(url) if url.starts_with("data:") => Decision::Redirect(url),
            _ => Decision::Block,
        }
    }
}

// The engine holds parsed rules; print nothing from them.
impl std::fmt::Debug for Matcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Matcher").finish_non_exhaustive()
    }
}

/// The longest prefix of `s` within [`MAX_URL_BYTES`], cut on a char boundary.
pub(crate) fn truncate(s: &str) -> &str {
    if s.len() <= MAX_URL_BYTES {
        return s;
    }
    let mut end = MAX_URL_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn is_network_scheme(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    ["http", "https", "ws", "wss"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ResourceType;

    const PAGE: &str = "https://news.example/story";

    fn matcher(rules: &str) -> Matcher {
        Matcher::new(vec![FilterList::new(rules).unwrap()]).unwrap()
    }

    fn decide(m: &Matcher, url: &str, ty: ResourceType) -> Decision {
        m.decide(&RequestInfo::new(url, PAGE, ty))
    }

    #[test]
    fn matcher_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Matcher>();
    }

    #[test]
    fn blocks_a_request_matching_a_domain_rule() {
        let m = matcher("||ads.example^");
        assert_eq!(
            decide(&m, "https://ads.example/banner.js", ResourceType::Script),
            Decision::Block
        );
        assert_eq!(
            decide(&m, "https://cdn.ads.example/x.png", ResourceType::Image),
            Decision::Block,
            "subdomains match ||domain^"
        );
    }

    #[test]
    fn allows_requests_that_match_no_rule() {
        let m = matcher("||ads.example^");
        assert_eq!(
            decide(&m, "https://news.example/app.js", ResourceType::Script),
            Decision::Allow
        );
        assert_eq!(
            decide(&m, "https://notads.example/x.js", ResourceType::Script),
            Decision::Allow,
            "a different domain ending in the same letters must not match"
        );
    }

    #[test]
    fn exception_rules_override_block_rules() {
        let m = matcher("||ads.example^\n@@||ads.example/consent.js");
        assert_eq!(
            decide(&m, "https://ads.example/consent.js", ResourceType::Script),
            Decision::Allow
        );
        assert_eq!(
            decide(&m, "https://ads.example/other.js", ResourceType::Script),
            Decision::Block
        );
    }

    #[test]
    fn important_rules_beat_exceptions() {
        let m = matcher("||ads.example^$important\n@@||ads.example^");
        assert_eq!(
            decide(&m, "https://ads.example/a.js", ResourceType::Script),
            Decision::Block
        );
    }

    #[test]
    fn third_party_option_spares_first_party_requests() {
        let m = matcher("||widgets.example^$third-party");
        let first_party = RequestInfo::new(
            "https://widgets.example/w.js",
            "https://widgets.example/",
            ResourceType::Script,
        );
        assert_eq!(m.decide(&first_party), Decision::Allow);
        assert_eq!(
            decide(&m, "https://widgets.example/w.js", ResourceType::Script),
            Decision::Block
        );
    }

    #[test]
    fn resource_type_options_are_respected() {
        let m = matcher("||media.example^$image");
        assert_eq!(
            decide(&m, "https://media.example/p.png", ResourceType::Image),
            Decision::Block
        );
        assert_eq!(
            decide(&m, "https://media.example/p.js", ResourceType::Script),
            Decision::Allow
        );
    }

    #[test]
    fn path_rules_block_matching_paths_only() {
        let m = matcher("/adserver/*");
        assert_eq!(
            decide(
                &m,
                "https://news.example/adserver/x.js",
                ResourceType::Script
            ),
            Decision::Block
        );
        assert_eq!(
            decide(&m, "https://news.example/static/x.js", ResourceType::Script),
            Decision::Allow
        );
    }

    #[test]
    fn rules_from_several_lists_are_combined() {
        let m = Matcher::new(vec![
            FilterList::new("||ads.example^").unwrap(),
            FilterList::new("||tracker.example^").unwrap(),
        ])
        .unwrap();
        assert_eq!(
            decide(&m, "https://ads.example/a.js", ResourceType::Script),
            Decision::Block
        );
        assert_eq!(
            decide(&m, "https://tracker.example/p.gif", ResourceType::Image),
            Decision::Block
        );
    }

    #[test]
    fn non_network_schemes_are_allowed_without_matching() {
        let m = matcher("*");
        for url in [
            "data:image/png;base64,AAAA",
            "blob:https://news.example/1",
            "about:blank",
        ] {
            assert_eq!(
                decide(&m, url, ResourceType::Image),
                Decision::Allow,
                "{url}"
            );
        }
    }

    #[test]
    fn scheme_check_is_case_insensitive() {
        let m = matcher("||ads.example^");
        assert_eq!(
            decide(&m, "HTTPS://ads.example/a.js", ResourceType::Script),
            Decision::Block
        );
    }

    #[test]
    fn regression_padding_a_url_past_the_limit_does_not_evade_blocking() {
        let m = matcher("||ads.example^");
        let url = format!("https://ads.example/p?{}", "a".repeat(MAX_URL_BYTES));
        assert_eq!(decide(&m, &url, ResourceType::Script), Decision::Block);
    }

    #[test]
    fn overlong_content_urls_are_still_allowed() {
        let m = matcher("||ads.example^");
        let url = format!("https://news.example/p?{}", "a".repeat(MAX_URL_BYTES));
        assert_eq!(decide(&m, &url, ResourceType::Script), Decision::Allow);
    }

    #[test]
    fn truncation_respects_char_boundaries() {
        let s = format!("{}é", "a".repeat(MAX_URL_BYTES - 1));
        let t = truncate(&s);
        assert_eq!(t.len(), MAX_URL_BYTES - 1);
        assert!(truncate("short") == "short");
    }

    #[test]
    fn unparsable_urls_are_allowed() {
        let m = matcher("||ads.example^");
        assert_eq!(
            decide(&m, "https://", ResourceType::Script),
            Decision::Allow
        );
    }

    #[test]
    fn garbage_lines_in_a_list_are_skipped() {
        let m = matcher("[Adblock Plus 2.0]\n! comment\n%%%garbage$$$\n||ads.example^");
        assert_eq!(
            decide(&m, "https://ads.example/a.js", ResourceType::Script),
            Decision::Block
        );
    }

    #[test]
    fn empty_rule_set_allows_everything() {
        let m = Matcher::new(Vec::new()).unwrap();
        assert_eq!(
            decide(&m, "https://ads.example/a.js", ResourceType::Script),
            Decision::Allow
        );
    }

    #[test]
    fn rejects_too_many_lists() {
        let lists = vec![FilterList::new("").unwrap(); crate::MAX_LISTS + 1];
        assert!(matches!(
            Matcher::new(lists),
            Err(Error::TooManyLists { .. })
        ));
    }
}
