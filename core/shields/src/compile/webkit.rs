//! Compiler for WebKit content-blocker JSON (`WKContentRuleList`).

use adblock::content_blocking::{CbRule, CbType};
use adblock::lists::{FilterSet, ParseOptions};
use pb_ports::{RuleFormat, RulePayload};
use serde_json::Value;

use super::redirect_rules::redirects_as_blocks;
use crate::list::check_count;
use crate::{Error, FilterList, SiteExceptions};

/// Most rules WebKit accepts in one content-rule list. Apple states the
/// limit as 150,000 (Apple Developer Forums thread 734111).
pub const MAX_WEBKIT_RULES: usize = 150_000;

/// Rules kept free in every compiled list for the per-site exception rule
/// added by [`append_site_exceptions`].
const RESERVED_RULES: usize = 1;

/// Compile filter lists into two WebKit rule lists, one JSON array per line:
/// element hiding first, then network rules. WebKit limits each list, and
/// the default lists together are over that limit.
///
/// Rules WebKit cannot express are dropped by `adblock-rust`. Output is
/// deterministic: the same lists always give the same bytes, so shells can
/// skip recompiling (an expensive WebKit step) when nothing changed.
pub(crate) fn compile(lists: Vec<FilterList>) -> Result<RulePayload, Error> {
    check_count(&lists)?;
    // Rewrite redirect rules first, so the important rules repeated
    // below are the rewritten ones too.
    let texts = redirects_as_blocks(lists.into_iter().map(FilterList::into_text).collect());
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
    let mut hiding = Vec::new();
    let mut network = Vec::new();
    for rule in &rules {
        let mut value = serde_json::to_value(rule).map_err(|_| Error::CompileFailed)?;
        sort_resource_types(&mut value);
        match rule.action.typ {
            CbType::CssDisplayNone => hiding.push(value),
            // An exception ends only the rules of its own list.
            CbType::IgnorePreviousRules => {
                hiding.push(value.clone());
                network.push(value);
            }
            _ => network.push(value),
        }
    }
    let mut bytes = Vec::new();
    for list in [&hiding, &network] {
        let limit = MAX_WEBKIT_RULES - RESERVED_RULES;
        if list.len() > limit {
            return Err(Error::TooManyRules {
                count: list.len(),
                limit,
            });
        }
        if !bytes.is_empty() {
            bytes.push(b'\n');
        }
        serde_json::to_writer(&mut bytes, list).map_err(|_| Error::CompileFailed)?;
    }
    Ok(RulePayload {
        format: RuleFormat::WebKitContentRules,
        bytes,
    })
}

/// Add one final rule to each list that turns its rules off on the excepted
/// sites (and their subdomains). WebKit matches `if-domain` against the
/// page's main document, so third-party requests on those pages load too.
pub(crate) fn append_site_exceptions(
    bytes: &[u8],
    exceptions: &SiteExceptions,
) -> Result<Vec<u8>, Error> {
    if exceptions.is_empty() {
        return Ok(bytes.to_vec());
    }
    let domains: Vec<String> = exceptions.hosts().iter().map(|h| format!("*{h}")).collect();
    let rule = serde_json::json!({
        "trigger": { "url-filter": ".*", "if-domain": domains },
        "action": { "type": "ignore-previous-rules" },
    });
    let rule = serde_json::to_vec(&rule).map_err(|_| Error::CompileFailed)?;
    let mut out = Vec::with_capacity(bytes.len() + 2 * (rule.len() + 1));
    // JSON escapes line breaks inside strings, so each one ends a list.
    for list in bytes.split(|b| *b == b'\n') {
        let body = list
            .strip_prefix(b"[")
            .and_then(|b| b.strip_suffix(b"]"))
            .ok_or(Error::CompileFailed)?;
        if !out.is_empty() {
            out.push(b'\n');
        }
        out.push(b'[');
        out.extend_from_slice(body);
        if !body.is_empty() {
            out.push(b',');
        }
        out.extend_from_slice(&rule);
        out.push(b']');
    }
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
        lists_in(&payload.bytes).concat()
    }

    fn lists_in(bytes: &[u8]) -> Vec<Vec<Value>> {
        bytes
            .split(|b| *b == b'\n')
            .map(|l| serde_json::from_slice(l).unwrap())
            .collect()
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
    fn empty_lists_compile_to_empty_json_arrays() {
        let payload = compile(Vec::new()).unwrap();
        assert_eq!(payload.bytes, b"[]\n[]");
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
    fn regression_hiding_and_network_rules_do_not_share_the_webkit_limit() {
        // The default lists hold more rules than WebKit takes in one list.
        let half = MAX_WEBKIT_RULES * 2 / 3;
        let text: String = (0..half)
            .map(|i| format!("##.ad{i}\n||host{i}.example^\n"))
            .collect();
        let payload = compile(vec![FilterList::new(text).unwrap()]).unwrap();
        let sizes: Vec<usize> = lists_in(&payload.bytes).iter().map(Vec::len).collect();
        assert!(sizes.iter().all(|n| *n >= half), "{sizes:?}");
    }

    #[test]
    fn exceptions_end_the_rules_of_both_lists() {
        let payload = compile(vec![
            FilterList::new("##.ad\n||a.example^\n@@||a.example/ok").unwrap(),
        ])
        .unwrap();
        for list in lists_in(&payload.bytes) {
            assert!(actions(&list).contains(&"ignore-previous-rules"));
        }
    }

    #[test]
    fn site_exceptions_end_each_list_with_an_ignore_rule_for_those_domains() {
        let payload = compile(vec![FilterList::new("||ads.example^").unwrap()]).unwrap();
        let ex = SiteExceptions::from_hosts(["a.test", "b.test"]).unwrap();
        let bytes = append_site_exceptions(&payload.bytes, &ex).unwrap();
        let before = lists_in(&payload.bytes);
        let after = lists_in(&bytes);
        assert_eq!(after.len(), 2);
        for (rules, old) in after.iter().zip(&before) {
            let last = rules.last().unwrap();
            assert_eq!(last["action"]["type"], "ignore-previous-rules");
            assert_eq!(
                last["trigger"]["if-domain"],
                serde_json::json!(["*a.test", "*b.test"])
            );
            assert_eq!(rules.len(), old.len() + 1);
        }
    }

    #[test]
    fn site_exceptions_work_on_an_empty_list_and_no_exceptions_change_nothing() {
        let empty = compile(Vec::new()).unwrap();
        let ex = SiteExceptions::from_hosts(["a.test"]).unwrap();
        let bytes = append_site_exceptions(&empty.bytes, &ex).unwrap();
        assert!(lists_in(&bytes).iter().all(|l| l.len() == 1));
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
