//! Compiler for WebKit content-blocker JSON (`WKContentRuleList`).

use adblock::content_blocking::{CbRule, CbType};
use adblock::lists::{FilterSet, ParseOptions};
use pb_ports::{RuleFormat, RulePayload};
use serde_json::Value;

use crate::list::check_count;
use crate::{Error, FilterList, SiteExceptions};

/// Most rules WebKit accepts in one content-rule list. Apple states the
/// limit as 150,000 (Apple Developer Forums thread 734111).
pub const MAX_WEBKIT_RULES: usize = 150_000;

/// Rules kept free in every compiled list for the per-site exception rule
/// added by [`append_site_exceptions`].
const RESERVED_RULES: usize = 1;

/// Compile network and cosmetic rules into one WebKit rule list.
///
/// Rules WebKit cannot express are dropped by `adblock-rust`. Output is
/// deterministic: the same lists always give the same bytes, so shells can
/// skip recompiling (an expensive WebKit step) when nothing changed.
pub(crate) fn compile(lists: Vec<FilterList>) -> Result<RulePayload, Error> {
    check_count(&lists)?;
    // Rewrite redirect rules first, so the important rules repeated
    // below are the rewritten ones too.
    let texts: Vec<String> = lists
        .into_iter()
        .map(|l| redirects_as_blocks(l.into_text()))
        .collect();
    let important = important_rules(&texts);
    let mut rules = to_content_blocking(texts.into_iter())?;
    // WebKit has no `$important`, and `adblock-rust` puts every exception
    // (`ignore-previous-rules`) last. Repeating the important block rules
    // after them makes them win over exceptions, as on per-request engines.
    if !important.is_empty() {
        let again = to_content_blocking(std::iter::once(important))?;
        rules.extend(
            again
                .into_iter()
                .filter(|r| matches!(r.action.typ, CbType::Block)),
        );
    }
    let limit = MAX_WEBKIT_RULES - RESERVED_RULES;
    if rules.len() > limit {
        return Err(Error::TooManyRules {
            count: rules.len(),
            limit,
        });
    }
    let mut values = rules
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Error::CompileFailed)?;
    values.iter_mut().for_each(sort_resource_types);
    let bytes = serde_json::to_vec(&values).map_err(|_| Error::CompileFailed)?;
    Ok(RulePayload {
        format: RuleFormat::WebKitContentRules,
        bytes,
    })
}

/// Add one final rule that turns every earlier rule off on the excepted
/// sites (and their subdomains). WebKit matches `if-domain` against the
/// page's main document, so third-party requests on those pages load too.
pub(crate) fn append_site_exceptions(
    bytes: &[u8],
    exceptions: &SiteExceptions,
) -> Result<Vec<u8>, Error> {
    let body = bytes
        .strip_prefix(b"[")
        .and_then(|b| b.strip_suffix(b"]"))
        .ok_or(Error::CompileFailed)?;
    if exceptions.is_empty() {
        return Ok(bytes.to_vec());
    }
    let domains: Vec<String> = exceptions.hosts().iter().map(|h| format!("*{h}")).collect();
    let rule = serde_json::json!({
        "trigger": { "url-filter": ".*", "if-domain": domains },
        "action": { "type": "ignore-previous-rules" },
    });
    let rule = serde_json::to_vec(&rule).map_err(|_| Error::CompileFailed)?;
    let mut out = Vec::with_capacity(bytes.len() + rule.len() + 1);
    out.push(b'[');
    out.extend_from_slice(body);
    if !body.is_empty() {
        out.push(b',');
    }
    out.extend_from_slice(&rule);
    out.push(b']');
    Ok(out)
}

fn to_content_blocking(texts: impl Iterator<Item = String>) -> Result<Vec<CbRule>, Error> {
    // Content-blocking conversion needs the list text, kept only in debug mode.
    let mut set = FilterSet::new(true);
    for text in texts {
        set.add_filter_list(text, ParseOptions::default());
    }
    let (rules, _used) = set
        .into_content_blocking()
        .map_err(|()| Error::CompileFailed)?;
    Ok(rules)
}

/// WebKit cannot serve a stand-in, and the converter drops every rule
/// with a `redirect=` option (or its `rewrite=` alias), which would let
/// those requests through. Rewrite them to mean what they mean for
/// blocking (ADR 0014):
/// - `redirect=` / `rewrite=` rules lose the option and stay block rules;
/// - `redirect-rule=` block rules are dropped: they never block alone;
/// - redirect exceptions of any kind lose the option and stay exceptions
///   (`adblock-rust` treats them as network exceptions too);
/// - a `badfilter` line for a redirect rule is dropped together with the
///   rule it disables (rewritten, it would disable a plain block rule).
fn redirects_as_blocks(text: String) -> String {
    if !(text.contains("redirect") || text.contains("rewrite=")) {
        return text;
    }
    let disabled: std::collections::HashSet<String> = text
        .lines()
        .filter_map(|l| {
            let r = RedirectLine::parse(l)?;
            r.badfilter.then(|| r.key())
        })
        .collect();
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let Some(r) = RedirectLine::parse(line) else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        let exception = r.pattern.starts_with("@@");
        if r.badfilter || (r.rule_only && !exception) || disabled.contains(&r.key()) {
            continue;
        }
        out.push_str(&r.rewritten());
        out.push('\n');
    }
    out
}

/// A network rule with a redirect option, split up.
struct RedirectLine<'a> {
    /// Everything before the options, `@@` included.
    pattern: &'a str,
    /// The other options, in their order, without `badfilter`.
    others: Vec<&'a str>,
    /// It has `badfilter`.
    badfilter: bool,
    /// Its redirect is a `redirect-rule=` (applies only if another rule
    /// blocks).
    rule_only: bool,
}

impl<'a> RedirectLine<'a> {
    /// `None` for lines without a redirect option (kept as they are).
    fn parse(line: &'a str) -> Option<Self> {
        let is_cosmetic = ["##", "#@#", "#$#", "#?#", "#%#", "$$"]
            .iter()
            .any(|m| line.contains(m));
        if is_cosmetic || line.starts_with(['!', '[']) {
            return None;
        }
        let (pattern, opts) = line.rsplit_once('$')?;
        let mut redirect = false;
        let mut rule_only = false;
        let mut badfilter = false;
        let mut others = Vec::new();
        for o in opts.split(',') {
            let name = o.trim().split('=').next().unwrap_or_default();
            match name {
                "redirect" | "rewrite" => redirect = true,
                "redirect-rule" => {
                    redirect = true;
                    rule_only = true;
                }
                "badfilter" => badfilter = true,
                _ => others.push(o),
            }
        }
        redirect.then_some(Self {
            pattern,
            others,
            badfilter,
            rule_only,
        })
    }

    /// The rule as WebKit gets it: the pattern with the other options.
    fn rewritten(&self) -> String {
        if self.others.is_empty() {
            self.pattern.to_owned()
        } else {
            format!("{}${}", self.pattern, self.others.join(","))
        }
    }

    /// Identifies the rule a `badfilter` line disables: the same pattern
    /// and options, in any order.
    fn key(&self) -> String {
        let mut opts = self.others.clone();
        opts.sort_unstable();
        format!("{}${}|{}", self.pattern, opts.join(","), self.rule_only)
    }
}

/// Network block rules carrying the `important` option, one per line.
fn important_rules(texts: &[String]) -> String {
    let mut out = String::new();
    for line in texts.iter().flat_map(|t| t.lines()) {
        if is_important_block_rule(line) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn is_important_block_rule(line: &str) -> bool {
    let line = line.trim();
    let is_other = line.starts_with(['!', '[']) || line.starts_with("@@") || line.contains('#');
    if is_other {
        return false;
    }
    line.rsplit_once('$')
        .is_some_and(|(_, opts)| opts.split(',').any(|o| o.trim() == "important"))
}

/// `resource-type` comes from a `HashSet`, whose order changes between runs.
fn sort_resource_types(rule: &mut Value) {
    if let Some(Value::Array(types)) = rule.pointer_mut("/trigger/resource-type") {
        types.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules_for(text: &str) -> Vec<Value> {
        let payload = compile(vec![FilterList::new(text).unwrap()]).unwrap();
        serde_json::from_slice(&payload.bytes).unwrap()
    }

    fn actions(rules: &[Value]) -> Vec<&str> {
        rules
            .iter()
            .filter_map(|r| r.pointer("/action/type").and_then(Value::as_str))
            .collect()
    }

    #[test]
    fn domain_rule_becomes_a_block_rule() {
        let rules = rules_for("||ads.example^");
        let block = rules
            .iter()
            .find(|r| r.pointer("/action/type") == Some(&Value::from("block")))
            .unwrap();
        let filter = block
            .pointer("/trigger/url-filter")
            .unwrap()
            .as_str()
            .unwrap();
        assert!(filter.contains("ads\\.example"), "{filter}");
    }

    #[test]
    fn exception_rule_becomes_ignore_previous_rules() {
        let rules = rules_for("||ads.example^\n@@||ads.example/consent.js");
        assert!(actions(&rules).contains(&"ignore-previous-rules"));
    }

    #[test]
    fn cosmetic_rule_becomes_css_display_none() {
        let rules = rules_for("##.ad-banner");
        let hide = rules
            .iter()
            .find(|r| r.pointer("/action/type") == Some(&Value::from("css-display-none")))
            .unwrap();
        assert_eq!(
            hide.pointer("/action/selector").and_then(Value::as_str),
            Some(".ad-banner")
        );
    }

    #[test]
    fn third_party_option_sets_load_type() {
        let rules = rules_for("||widgets.example^$third-party");
        let block = rules
            .iter()
            .find(|r| r.pointer("/action/type") == Some(&Value::from("block")))
            .unwrap();
        assert_eq!(
            block.pointer("/trigger/load-type"),
            Some(&serde_json::json!(["third-party"]))
        );
    }

    #[test]
    fn important_block_rules_come_after_exceptions() {
        let rules = rules_for("||ads.example^$important\n@@||ads.example^");
        let acts = actions(&rules);
        let last_ignore = acts
            .iter()
            .rposition(|a| *a == "ignore-previous-rules")
            .unwrap();
        let last_block = acts.iter().rposition(|a| *a == "block").unwrap();
        assert!(last_block > last_ignore, "{acts:?}");
    }

    #[test]
    fn only_network_block_rules_count_as_important() {
        assert!(is_important_block_rule("||a.example^$important"));
        assert!(is_important_block_rule("||a.example^$script,important"));
        assert!(!is_important_block_rule("@@||a.example^$important"));
        assert!(!is_important_block_rule("! ||a.example^$important"));
        assert!(!is_important_block_rule("a.example##.ad"));
        assert!(!is_important_block_rule("||a.example^$script"));
        assert!(!is_important_block_rule("||important.example^"));
    }

    #[test]
    fn output_is_deterministic() {
        let text = "||a.example^$script,image,stylesheet,font,media\n||b.example^$xmlhttprequest,subdocument";
        let lists = vec![FilterList::new(text).unwrap()];
        let first = compile(lists.clone()).unwrap();
        for _ in 0..5 {
            assert_eq!(compile(lists.clone()).unwrap(), first);
        }
    }

    #[test]
    fn resource_types_are_sorted() {
        let rules = rules_for("||a.example^$script,image,font");
        let block = rules
            .iter()
            .find(|r| r.pointer("/trigger/resource-type").is_some())
            .unwrap();
        let types: Vec<&str> = block
            .pointer("/trigger/resource-type")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut sorted = types.clone();
        sorted.sort_unstable();
        assert_eq!(types, sorted);
    }

    #[test]
    fn empty_lists_compile_to_a_json_array() {
        let payload = compile(Vec::new()).unwrap();
        let v: Value = serde_json::from_slice(&payload.bytes).unwrap();
        assert!(v.is_array());
    }

    #[test]
    fn rule_count_over_the_webkit_limit_is_rejected() {
        let text: String = (0..=MAX_WEBKIT_RULES)
            .map(|i| format!("||host{i}.example^\n"))
            .collect();
        let out = compile(vec![FilterList::new(text).unwrap()]);
        // One slot stays free for the site-exception rule.
        let limit = MAX_WEBKIT_RULES - RESERVED_RULES;
        assert!(
            matches!(out, Err(Error::TooManyRules { limit: l, .. }) if l == limit),
            "{out:?}"
        );
    }

    #[test]
    fn site_exceptions_add_one_final_ignore_rule_for_those_domains() {
        let payload = compile(vec![FilterList::new("||ads.example^").unwrap()]).unwrap();
        let ex = SiteExceptions::from_hosts(["a.test", "b.test"]).unwrap();
        let bytes = append_site_exceptions(&payload.bytes, &ex).unwrap();
        let rules: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        let last = rules.last().unwrap();
        assert_eq!(last["action"]["type"], "ignore-previous-rules");
        assert_eq!(
            last["trigger"]["if-domain"],
            serde_json::json!(["*a.test", "*b.test"])
        );
        assert_eq!(rules.len(), actions(&rules_for("||ads.example^")).len() + 1);
    }

    #[test]
    fn site_exceptions_work_on_an_empty_list_and_no_exceptions_change_nothing() {
        let empty = compile(Vec::new()).unwrap();
        let ex = SiteExceptions::from_hosts(["a.test"]).unwrap();
        let bytes = append_site_exceptions(&empty.bytes, &ex).unwrap();
        let rules: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(rules.len(), 1);
        let same = append_site_exceptions(&empty.bytes, &SiteExceptions::new()).unwrap();
        assert_eq!(same, empty.bytes);
        assert_eq!(
            append_site_exceptions(b"not json", &ex),
            Err(Error::CompileFailed)
        );
    }

    #[test]
    fn regression_redirect_rules_still_block_on_webkit() {
        let rules = rules_for(
            "||analytics.example/ga.js$script,redirect=noop.js\n||pixel.example^$redirect=1x1.gif",
        );
        let blocks = actions(&rules).iter().filter(|a| **a == "block").count();
        assert_eq!(blocks, 2, "{rules:?}");
        let filters: Vec<&str> = rules
            .iter()
            .filter_map(|r| r.pointer("/trigger/url-filter").and_then(Value::as_str))
            .collect();
        assert!(
            filters.iter().any(|f| f.contains("analytics")),
            "{filters:?}"
        );
        assert!(filters.iter().any(|f| f.contains("pixel")), "{filters:?}");
    }

    #[test]
    fn redirect_lines_are_rewritten_for_blocking() {
        let out = redirects_as_blocks(
            "||cdn.test/a.js$redirect-rule=noop.js
@@||ok.test^$redirect=noop.js,domain=a.test
@@||ok2.test^$redirect-rule=noop.js
||ads.example^$script,redirect=noop.js,third-party
||ads.example^$redirect=noop.js
||rw.example^$script,rewrite=abp-resource:blank-js
||bad.example^$redirect=noop.js,script
||bad.example^$script,redirect=noop.js,badfilter
||bad.example^
news.test##.ad
! redirect=noop.js
"
            .to_owned(),
        );
        assert_eq!(
            out,
            "@@||ok.test^$domain=a.test
@@||ok2.test^
||ads.example^$script,third-party
||ads.example^
||rw.example^$script
||bad.example^
news.test##.ad
! redirect=noop.js
"
        );
    }

    #[test]
    fn regression_important_redirect_rules_still_beat_exceptions_on_webkit() {
        let rules = rules_for("||a.example^$redirect=noop.js,important\n@@||a.example^");
        // The important block rule is repeated after the exception.
        assert_eq!(actions(&rules).last(), Some(&"block"), "{rules:?}");
    }

    #[test]
    fn regression_rewrite_rules_still_block_on_webkit() {
        let rules = rules_for("||a.example^$script,rewrite=abp-resource:blank-js");
        assert!(actions(&rules).contains(&"block"), "{rules:?}");
    }
}
