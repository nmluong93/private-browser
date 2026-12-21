//! Compiler for WebKit content-blocker JSON (`WKContentRuleList`).

use adblock::lists::{FilterSet, ParseOptions};
use pb_ports::{RuleFormat, RulePayload};
use serde_json::Value;

use crate::list::check_count;
use crate::{Error, FilterList};

/// Most rules WebKit accepts in one content-rule list. Apple states the
/// limit as 150,000 (Apple Developer Forums thread 734111).
pub const MAX_WEBKIT_RULES: usize = 150_000;

/// Compile network and cosmetic rules into one WebKit rule list.
///
/// Rules WebKit cannot express are dropped by `adblock-rust`. Output is
/// deterministic: the same lists always give the same bytes, so shells can
/// skip recompiling (an expensive WebKit step) when nothing changed.
pub(crate) fn compile(lists: Vec<FilterList>) -> Result<RulePayload, Error> {
    check_count(&lists)?;
    // Content-blocking conversion needs the list text, kept only in debug mode.
    let mut set = FilterSet::new(true);
    for list in lists {
        set.add_filter_list(list.into_text(), ParseOptions::default());
    }
    let (rules, _used) = set
        .into_content_blocking()
        .map_err(|()| Error::CompileFailed)?;
    if rules.len() > MAX_WEBKIT_RULES {
        return Err(Error::TooManyRules {
            count: rules.len(),
            limit: MAX_WEBKIT_RULES,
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
        assert!(
            matches!(
                out,
                Err(Error::TooManyRules {
                    limit: MAX_WEBKIT_RULES,
                    ..
                })
            ),
            "{out:?}"
        );
    }
}
