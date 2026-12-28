//! A simulated Gecko `declarativeNetRequest` engine, for testing compiled
//! rules without a device. It follows the DNR semantics the core relies
//! on (MDN, "declarativeNetRequest"):
//! - the matching rule with the highest priority decides; on a tie,
//!   `allow` beats `allowAllRequests`, which beats `block`;
//! - an `allowAllRequests` rule matching the page lets every request the
//!   page makes load, unless a request rule has a higher priority;
//! - rules without resource types never match `main_frame`.
//!
//! It refuses what Gecko refuses: bad JSON, duplicate or zero ids, empty
//! lists, a `urlFilter` starting with `||*` or not ASCII, a bad regex,
//! more than 1,000 regex rules, and `allowAllRequests` on other types.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::sync::Mutex;

use regex::{Regex, RegexBuilder};
use serde_json::Value;

use super::lock;
use super::webkit::{host, registrable};
use crate::{PortError, RuleFormat, RulePayload, ShieldsTarget};

const MAX_REGEX_RULES: usize = 1_000;
const MAX_RULES: usize = 300_000;

const TYPES: [&str; 12] = [
    "main_frame",
    "sub_frame",
    "stylesheet",
    "script",
    "image",
    "font",
    "object",
    "xmlhttprequest",
    "ping",
    "media",
    "websocket",
    "other",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    // Order is DNR's tie-break order, weakest first.
    Block,
    AllowAll,
    Allow,
}

#[derive(Debug)]
struct Rule {
    priority: u64,
    action: Action,
    filter: Option<Regex>,
    third_party: Option<bool>,
    initiators: Option<Vec<String>>,
    not_initiators: Vec<String>,
    requests: Option<Vec<String>>,
    not_requests: Vec<String>,
    types: Option<Vec<String>>,
    not_types: Vec<String>,
}

/// [`ShieldsTarget`] that accepts DNR rule JSON and can then answer
/// whether Gecko would block a request.
#[derive(Debug, Default)]
pub struct SimulatedGeckoTarget {
    rules: Mutex<Vec<Rule>>,
}

impl SimulatedGeckoTarget {
    /// Number of active rules.
    pub fn rule_count(&self) -> usize {
        lock(&self.rules).len()
    }

    /// Would Gecko block a request for `url` of DNR type `resource_type`
    /// (`script`, `image`, `sub_frame`, `main_frame`, ...) made by the
    /// page at `page_url`?
    pub fn would_block(&self, url: &str, page_url: &str, resource_type: &str) -> bool {
        let rules = lock(&self.rules);
        // `allowAllRequests` for the page the request comes from.
        let page_allowed = rules
            .iter()
            .filter(|r| r.action == Action::AllowAll)
            .filter(|r| r.matches(page_url, None, "main_frame"))
            .map(|r| r.priority)
            .max();
        let initiator = (resource_type != "main_frame").then(|| host(page_url));
        let best = rules
            .iter()
            .filter(|r| {
                r.action != Action::AllowAll || matches!(resource_type, "main_frame" | "sub_frame")
            })
            .filter(|r| r.matches(url, initiator, resource_type))
            .max_by_key(|r| (r.priority, r.action));
        match (best, page_allowed) {
            (Some(r), allowed) if r.action == Action::Block => {
                allowed.is_none_or(|p| r.priority > p)
            }
            _ => false,
        }
    }
}

fn domain_in(host: &str, list: &[String]) -> bool {
    list.iter()
        .any(|d| host == d || host.ends_with(&format!(".{d}")))
}

impl Rule {
    fn matches(&self, url: &str, initiator: Option<&str>, ty: &str) -> bool {
        if let Some(f) = &self.filter
            && !f.is_match(url)
        {
            return false;
        }
        match &self.types {
            Some(t) if !t.iter().any(|x| x == ty) => return false,
            None if ty == "main_frame" => return false,
            _ => {}
        }
        if self.not_types.iter().any(|x| x == ty) {
            return false;
        }
        let req_host = host(url);
        if let Some(third) = self.third_party {
            let is_third = initiator.is_some_and(|i| registrable(i) != registrable(req_host));
            if third != is_third {
                return false;
            }
        }
        if let Some(list) = &self.initiators
            && !initiator.is_some_and(|i| domain_in(i, list))
        {
            return false;
        }
        if initiator.is_some_and(|i| domain_in(i, &self.not_initiators)) {
            return false;
        }
        if let Some(list) = &self.requests
            && !domain_in(req_host, list)
        {
            return false;
        }
        !domain_in(req_host, &self.not_requests)
    }

    fn parse(v: &Value, ids: &mut HashSet<u64>, regexes: &mut usize) -> Result<Self, PortError> {
        let invalid = |why: &str| PortError::Platform(format!("invalid DNR rule: {why}"));
        let id = v["id"]
            .as_u64()
            .filter(|i| *i >= 1)
            .ok_or_else(|| invalid("id"))?;
        if !ids.insert(id) {
            return Err(invalid("duplicate id"));
        }
        let priority = match v.get("priority") {
            None => 1,
            Some(p) => p
                .as_u64()
                .filter(|p| *p >= 1)
                .ok_or_else(|| invalid("priority"))?,
        };
        let action = match v["action"]["type"].as_str() {
            Some("block") => Action::Block,
            Some("allow") => Action::Allow,
            Some("allowAllRequests") => Action::AllowAll,
            _ => return Err(invalid("action")),
        };
        let c = &v["condition"];
        let strings = |key: &str| -> Result<Option<Vec<String>>, PortError> {
            match c.get(key) {
                None => Ok(None),
                Some(Value::Array(a)) if !a.is_empty() => a
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .filter(|s| s.is_ascii())
                            .map(str::to_owned)
                            .ok_or_else(|| invalid(key))
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(Some),
                _ => Err(invalid(key)),
            }
        };
        let case_sensitive = c["isUrlFilterCaseSensitive"].as_bool().unwrap_or(false);
        let filter = match (c.get("urlFilter"), c.get("regexFilter")) {
            (Some(_), Some(_)) => return Err(invalid("two filters")),
            (Some(f), None) => {
                let f = f.as_str().filter(|f| !f.is_empty() && f.is_ascii());
                let f = f.ok_or_else(|| invalid("urlFilter"))?;
                if f.starts_with("||*") {
                    return Err(invalid("urlFilter starts with ||*"));
                }
                Some(url_filter_regex(f, case_sensitive)?)
            }
            (None, Some(r)) => {
                *regexes += 1;
                if *regexes > MAX_REGEX_RULES {
                    return Err(invalid("too many regex rules"));
                }
                let r = r
                    .as_str()
                    .filter(|r| r.is_ascii())
                    .ok_or_else(|| invalid("regex"))?;
                Some(
                    RegexBuilder::new(r)
                        .case_insensitive(!case_sensitive)
                        .build()
                        .map_err(|_| invalid("regex"))?,
                )
            }
            (None, None) => None,
        };
        let third_party = match c["domainType"].as_str() {
            None => None,
            Some("thirdParty") => Some(true),
            Some("firstParty") => Some(false),
            Some(_) => return Err(invalid("domainType")),
        };
        let types = strings("resourceTypes")?;
        let not_types = strings("excludedResourceTypes")?.unwrap_or_default();
        for t in types.iter().flatten().chain(&not_types) {
            if !TYPES.contains(&t.as_str()) {
                return Err(invalid("resource type"));
            }
        }
        if action == Action::AllowAll
            && !types
                .as_ref()
                .is_some_and(|t| t.iter().all(|x| x == "main_frame" || x == "sub_frame"))
        {
            return Err(invalid("allowAllRequests needs frame types"));
        }
        Ok(Self {
            priority,
            action,
            filter,
            third_party,
            initiators: strings("initiatorDomains")?,
            not_initiators: strings("excludedInitiatorDomains")?.unwrap_or_default(),
            requests: strings("requestDomains")?,
            not_requests: strings("excludedRequestDomains")?.unwrap_or_default(),
            types,
            not_types,
        })
    }
}

/// A DNR `urlFilter` as a regex: `*` any text, `^` a separator or the
/// end, a leading `||` the start of the host or of one of its labels, a
/// leading or trailing `|` the start or end of the URL.
fn url_filter_regex(filter: &str, case_sensitive: bool) -> Result<Regex, PortError> {
    let mut re = String::new();
    let mut rest = filter;
    if let Some(r) = rest.strip_prefix("||") {
        re.push_str(r"^[a-z][a-z0-9+.\-]*://(?:[^/?#@]*@)?(?:[^/?#:]*\.)?");
        rest = r;
    } else if let Some(r) = rest.strip_prefix('|') {
        re.push('^');
        rest = r;
    }
    let (body, end) = match rest.strip_suffix('|') {
        Some(b) => (b, true),
        None => (rest, false),
    };
    for ch in body.chars() {
        match ch {
            '*' => re.push_str(".*"),
            '^' => re.push_str(r"(?:[^A-Za-z0-9_\-.%]|$)"),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    if end {
        re.push('$');
    }
    RegexBuilder::new(&re)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|_| PortError::Platform("invalid DNR rule: urlFilter".into()))
}

impl ShieldsTarget for SimulatedGeckoTarget {
    fn accepted_formats(&self) -> Vec<RuleFormat> {
        vec![RuleFormat::GeckoExtension]
    }

    fn apply(&self, payload: &RulePayload) -> Result<(), PortError> {
        if payload.format != RuleFormat::GeckoExtension {
            return Err(PortError::Unsupported);
        }
        let json: Value = serde_json::from_slice(&payload.bytes)
            .map_err(|_| PortError::Platform("rules are not JSON".into()))?;
        let list = json
            .as_array()
            .ok_or_else(|| PortError::Platform("rules are not a JSON array".into()))?;
        if list.len() > MAX_RULES {
            return Err(PortError::Platform("too many rules".into()));
        }
        let mut ids = HashSet::new();
        let mut regexes = 0;
        let parsed = list
            .iter()
            .map(|v| Rule::parse(v, &mut ids, &mut regexes))
            .collect::<Result<Vec<_>, _>>()?;
        // Replace only after every rule parsed, so a bad update keeps the
        // previous rules.
        *lock(&self.rules) = parsed;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(json: &str) -> Result<SimulatedGeckoTarget, PortError> {
        let t = SimulatedGeckoTarget::default();
        t.apply(&RulePayload {
            format: RuleFormat::GeckoExtension,
            bytes: json.as_bytes().to_vec(),
        })?;
        Ok(t)
    }

    const PAGE: &str = "https://news.example/story";

    #[test]
    fn the_highest_priority_rule_decides() {
        let t = target(
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example^"}},
                {"id":2,"priority":2,"action":{"type":"allow"},"condition":{"urlFilter":"||ads.example/ok"}},
                {"id":3,"priority":3,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example/ok/bad"}}]"#,
        )
        .unwrap();
        assert!(t.would_block("https://ads.example/x.js", PAGE, "script"));
        assert!(t.would_block("https://sub.ads.example/x.js", PAGE, "script"));
        assert!(!t.would_block("https://notads.example/x.js", PAGE, "script"));
        assert!(!t.would_block("https://ads.example/ok/x.js", PAGE, "script"));
        assert!(t.would_block("https://ads.example/ok/bad.js", PAGE, "script"));
        assert!(
            !t.would_block("https://ads.example/", "", "main_frame"),
            "rules without types skip main_frame"
        );
    }

    #[test]
    fn allow_all_requests_covers_the_page_below_its_priority() {
        let t = target(
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example^"}},
                {"id":2,"priority":3,"action":{"type":"block"},"condition":{"urlFilter":"||evil.example^"}},
                {"id":9,"priority":2,"action":{"type":"allowAllRequests"},
                 "condition":{"requestDomains":["news.example"],"resourceTypes":["main_frame","sub_frame"]}}]"#,
        )
        .unwrap();
        assert!(!t.would_block("https://ads.example/x.js", PAGE, "script"));
        assert!(t.would_block("https://evil.example/x.js", PAGE, "script"));
        assert!(t.would_block(
            "https://ads.example/x.js",
            "https://other.example/",
            "script"
        ));
    }

    #[test]
    fn conditions_follow_dnr() {
        let t = target(
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||w.example^",
                 "domainType":"thirdParty","resourceTypes":["script"],
                 "initiatorDomains":["news.example"],"excludedInitiatorDomains":["a.news.example"]}},
                {"id":2,"action":{"type":"block"},"condition":{"urlFilter":"/ads/*.gif|",
                 "excludedResourceTypes":["image"],"excludedRequestDomains":["ok.example"]}}]"#,
        )
        .unwrap();
        assert!(t.would_block("https://w.example/a.js", PAGE, "script"));
        assert!(!t.would_block("https://w.example/a.js", PAGE, "image"));
        assert!(!t.would_block("https://w.example/a.js", "https://w.example/", "script"));
        assert!(!t.would_block(
            "https://w.example/a.js",
            "https://a.news.example/",
            "script"
        ));
        assert!(!t.would_block("https://w.example/a.js", "https://other.example/", "script"));
        assert!(t.would_block("https://x.example/ads/1.gif", PAGE, "xmlhttprequest"));
        assert!(!t.would_block("https://x.example/ads/1.gif?x", PAGE, "xmlhttprequest"));
        assert!(!t.would_block("https://x.example/ads/1.gif", PAGE, "image"));
        assert!(!t.would_block("https://ok.example/ads/1.gif", PAGE, "other"));
    }

    #[test]
    fn what_gecko_refuses_is_refused_and_keeps_old_rules() {
        for bad in [
            "nope",
            "{}",
            r#"[{"id":0,"action":{"type":"block"},"condition":{"urlFilter":"a"}}]"#,
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"a"}},{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"b"}}]"#,
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||*a"}}]"#,
            r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":""}}]"#,
            r#"[{"id":1,"action":{"type":"block"},"condition":{"resourceTypes":[]}}]"#,
            r#"[{"id":1,"action":{"type":"block"},"condition":{"regexFilter":"("}}]"#,
            r#"[{"id":1,"action":{"type":"allowAllRequests"},"condition":{"resourceTypes":["script"]}}]"#,
            r#"[{"id":1,"action":{"type":"teleport"},"condition":{}}]"#,
        ] {
            assert!(target(bad).is_err(), "{bad}");
        }
        let t = target(r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"a"}}]"#)
            .unwrap();
        let bad = RulePayload {
            format: RuleFormat::GeckoExtension,
            bytes: b"[1]".to_vec(),
        };
        assert!(t.apply(&bad).is_err());
        assert_eq!(t.rule_count(), 1);
        let webkit = RulePayload {
            format: RuleFormat::WebKitContentRules,
            bytes: b"[]".to_vec(),
        };
        assert_eq!(t.apply(&webkit), Err(PortError::Unsupported));
    }

    #[test]
    fn separators_and_anchors_follow_the_pattern_syntax() {
        let re = url_filter_regex("||a.example^", false).unwrap();
        assert!(re.is_match("https://a.example/"));
        assert!(re.is_match("https://a.example"));
        assert!(re.is_match("http://x.A.EXAMPLE:8080/"));
        assert!(!re.is_match("https://a.example.evil/"));
        assert!(!re.is_match("https://ba.example/"));
        let start = url_filter_regex("|https://x", true).unwrap();
        assert!(start.is_match("https://x.example/"));
        assert!(!start.is_match("http://y/?https://x"));
        assert!(!start.is_match("HTTPS://X.example/"));
    }
}
