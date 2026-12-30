//! A simulated WebKit content-rule engine, for testing compiled rules
//! without a device. It follows the `WKContentRuleList` semantics the core
//! relies on: rules run in order, `block` sets the request to blocked,
//! `ignore-previous-rules` clears it, and `css-display-none` does not affect
//! network requests.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;

use regex::{Regex, RegexBuilder};
use serde_json::Value;

use super::lock;
use crate::{PortError, RuleFormat, RulePayload, ShieldsTarget};

/// Most rules WebKit accepts in one list.
const WEBKIT_RULE_LIMIT: usize = 150_000;

#[derive(Debug)]
enum Action {
    Block,
    IgnorePrevious,
    Other,
}

#[derive(Debug)]
struct Rule {
    action: Action,
    url_filter: Regex,
    resource_types: Option<Vec<String>>,
    load_type: Option<String>,
    if_domain: Option<Vec<String>>,
    unless_domain: Option<Vec<String>>,
}

/// [`ShieldsTarget`] that accepts WebKit JSON, rejects what WebKit would
/// reject (bad JSON, bad regex, too many rules) and can then answer whether a
/// request would be blocked.
#[derive(Debug, Default)]
pub struct SimulatedWebKitTarget {
    lists: Mutex<Vec<Vec<Rule>>>,
}

impl SimulatedWebKitTarget {
    /// Number of active rules.
    pub fn rule_count(&self) -> usize {
        lock(&self.lists).iter().map(Vec::len).sum()
    }

    /// Would WebKit block a request for `url` made by the page at
    /// `page_url`? `resource_type` is a WebKit name: `document`, `image`,
    /// `style-sheet`, `script`, `font`, `raw`, `media`, ...
    pub fn would_block(&self, url: &str, page_url: &str, resource_type: &str) -> bool {
        let page_host = host(page_url);
        let third_party = registrable(host(url)) != registrable(page_host);
        // WebKit runs each list on its own; one that blocks is enough.
        lock(&self.lists)
            .iter()
            .any(|rules| Self::list_blocks(rules, url, page_host, third_party, resource_type))
    }

    fn list_blocks(
        rules: &[Rule],
        url: &str,
        page_host: &str,
        third_party: bool,
        resource_type: &str,
    ) -> bool {
        let mut blocked = false;
        for rule in rules {
            if !rule.matches(url, page_host, third_party, resource_type) {
                continue;
            }
            match rule.action {
                Action::Block => blocked = true,
                Action::IgnorePrevious => blocked = false,
                Action::Other => {}
            }
        }
        blocked
    }
}

impl Rule {
    fn parse(v: &Value) -> Result<Self, PortError> {
        let invalid = || PortError::Platform("invalid content rule".into());
        let action = match v.pointer("/action/type").and_then(Value::as_str) {
            Some("block") => Action::Block,
            Some("ignore-previous-rules") => Action::IgnorePrevious,
            Some("css-display-none" | "block-cookies" | "make-https") => Action::Other,
            _ => return Err(invalid()),
        };
        let filter = v
            .pointer("/trigger/url-filter")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if !webkit_accepts(filter) {
            return Err(invalid());
        }
        let case_sensitive = v
            .pointer("/trigger/url-filter-is-case-sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let url_filter = RegexBuilder::new(filter)
            .case_insensitive(!case_sensitive)
            .build()
            .map_err(|_| invalid())?;
        let strings = |p: &str| -> Option<Vec<String>> {
            v.pointer(p).and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
        };
        let load_type = match strings("/trigger/load-type").as_deref() {
            Some([one]) => Some(one.clone()),
            _ => None,
        };
        Ok(Self {
            action,
            url_filter,
            resource_types: strings("/trigger/resource-type"),
            load_type,
            if_domain: strings("/trigger/if-domain"),
            unless_domain: strings("/trigger/unless-domain"),
        })
    }

    fn matches(&self, url: &str, page_host: &str, third_party: bool, ty: &str) -> bool {
        if !self.url_filter.is_match(url) {
            return false;
        }
        if let Some(types) = &self.resource_types
            && !types.iter().any(|t| t == ty)
        {
            return false;
        }
        match self.load_type.as_deref() {
            Some("third-party") if !third_party => return false,
            Some("first-party") if third_party => return false,
            _ => {}
        }
        if let Some(domains) = &self.if_domain
            && !domains.iter().any(|d| domain_matches(d, page_host))
        {
            return false;
        }
        if let Some(domains) = &self.unless_domain
            && domains.iter().any(|d| domain_matches(d, page_host))
        {
            return false;
        }
        true
    }
}

impl ShieldsTarget for SimulatedWebKitTarget {
    fn accepted_formats(&self) -> Vec<RuleFormat> {
        vec![RuleFormat::WebKitContentRules]
    }

    fn apply(&self, payload: &RulePayload) -> Result<(), PortError> {
        if payload.format != RuleFormat::WebKitContentRules {
            return Err(PortError::Unsupported);
        }
        let mut lists = Vec::new();
        for json in serde_json::Deserializer::from_slice(&payload.bytes).into_iter::<Value>() {
            let json = json.map_err(|_| PortError::Platform("rules are not JSON".into()))?;
            let list = json
                .as_array()
                .ok_or_else(|| PortError::Platform("rules are not a JSON array".into()))?;
            if list.len() > WEBKIT_RULE_LIMIT {
                return Err(PortError::Platform("too many rules".into()));
            }
            lists.push(
                list.iter()
                    .map(Rule::parse)
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        // Replace only after every list compiled, as the shells do.
        *lock(&self.lists) = lists;
        Ok(())
    }
}

/// WebKit's `url-filter` regex is a small subset: ASCII only, no
/// alternation (`|`), no counted repetition (`{n}`), no groups with `(?`,
/// and no character-class escapes such as `\d`, `\w`, `\s` or `\b`.
fn webkit_accepts(filter: &str) -> bool {
    if !filter.is_ascii() {
        return false;
    }
    let mut chars = filter.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(e) if e.is_ascii_alphanumeric() => return false,
                Some(_) => {}
                None => return false,
            },
            '|' | '{' => return false,
            '(' if chars.peek() == Some(&'?') => return false,
            _ => {}
        }
    }
    true
}

/// `*example.com` matches the domain and its subdomains; `example.com` only itself.
fn domain_matches(pattern: &str, host: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(base) => host == base || host.ends_with(&format!(".{base}")),
        None => host == pattern,
    }
}

pub(super) fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    &rest[..end]
}

/// Last two labels: good enough for the single-label test TLDs the
/// simulations use (`.example`, `.test`).
pub(super) fn registrable(host: &str) -> &str {
    let mut dots = host.rmatch_indices('.');
    dots.nth(1).map_or(host, |(i, _)| &host[i + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(json: &str) -> SimulatedWebKitTarget {
        let t = SimulatedWebKitTarget::default();
        t.apply(&RulePayload {
            format: RuleFormat::WebKitContentRules,
            bytes: json.as_bytes().to_vec(),
        })
        .unwrap();
        t
    }

    const PAGE: &str = "https://news.example/";

    #[test]
    fn later_ignore_previous_rules_unblocks() {
        let t = target(
            r#"[{"trigger":{"url-filter":"ads\\.example"},"action":{"type":"block"}},
                {"trigger":{"url-filter":"ads\\.example/ok"},"action":{"type":"ignore-previous-rules"}}]"#,
        );
        assert!(t.would_block("https://ads.example/x", PAGE, "script"));
        assert!(!t.would_block("https://ads.example/ok", PAGE, "script"));
    }

    #[test]
    fn an_exception_only_unblocks_within_its_own_list() {
        const BLOCK: &str =
            r#"[{"trigger":{"url-filter":"ads\\.example"},"action":{"type":"block"}}]"#;
        const ALLOW: &str = r#"[{"trigger":{"url-filter":"ads\\.example"},"action":{"type":"ignore-previous-rules"}}]"#;
        let t = target(&format!("{BLOCK}\n{ALLOW}"));
        assert_eq!(t.rule_count(), 2);
        assert!(t.would_block("https://ads.example/x", PAGE, "script"));
    }

    #[test]
    fn resource_type_and_load_type_limit_a_rule() {
        let t = target(
            r#"[{"trigger":{"url-filter":"cdn\\.example","resource-type":["image"],"load-type":["third-party"]},"action":{"type":"block"}}]"#,
        );
        assert!(t.would_block("https://cdn.example/a.png", PAGE, "image"));
        assert!(!t.would_block("https://cdn.example/a.js", PAGE, "script"));
        assert!(!t.would_block(
            "https://cdn.example/a.png",
            "https://www.cdn.example/",
            "image"
        ));
    }

    #[test]
    fn if_domain_and_unless_domain_use_the_page_host() {
        let t = target(
            r#"[{"trigger":{"url-filter":"x\\.example","if-domain":["*news.example"]},"action":{"type":"block"}},
                {"trigger":{"url-filter":"y\\.example","unless-domain":["news.example"]},"action":{"type":"block"}}]"#,
        );
        assert!(t.would_block("https://x.example/", "https://m.news.example/", "script"));
        assert!(!t.would_block("https://x.example/", "https://other.example/", "script"));
        assert!(!t.would_block("https://y.example/", PAGE, "script"));
        assert!(t.would_block("https://y.example/", "https://other.example/", "script"));
    }

    #[test]
    fn invalid_payloads_are_rejected_and_keep_previous_rules() {
        let t = target(r#"[{"trigger":{"url-filter":"ads"},"action":{"type":"block"}}]"#);
        for bad in [
            "not json",
            "{}",
            r#"[{"trigger":{"url-filter":"("},"action":{"type":"block"}}]"#,
        ] {
            let r = t.apply(&RulePayload {
                format: RuleFormat::WebKitContentRules,
                bytes: bad.as_bytes().to_vec(),
            });
            assert!(r.is_err(), "{bad}");
            assert_eq!(t.rule_count(), 1, "{bad}");
        }
    }

    #[test]
    fn regex_features_webkit_lacks_are_rejected() {
        for bad in [
            "a|b",
            "a{2}",
            "\\d+",
            "\\w",
            "\\bx",
            "(?:a)",
            "caf\u{e9}",
            "x\\",
        ] {
            assert!(!webkit_accepts(bad), "{bad}");
        }
        for ok in [
            "^https?://",
            "ads\\.example",
            "[^a-z0-9]",
            "a*b+c?",
            "\\|",
            "(a)",
        ] {
            assert!(webkit_accepts(ok), "{ok}");
        }
    }

    #[test]
    fn registrable_domain_is_the_last_two_labels() {
        assert_eq!(registrable("a.b.news.example"), "news.example");
        assert_eq!(registrable("news.example"), "news.example");
        assert_eq!(registrable("localhost"), "localhost");
    }
}
