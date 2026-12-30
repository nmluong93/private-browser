//! Joins WebKit element-hiding rules that apply on the same pages.
//!
//! `adblock-rust` writes one `css-display-none` rule per selector, and the
//! rules of EasyList, EasyPrivacy and the cookie list together are then
//! more than one content-rule list may hold. WebKit takes a selector list,
//! so rules with the same trigger become a few rules.

use std::collections::HashMap;

use serde_json::Value;

/// Most selectors joined into one rule. WebKit drops a whole rule when it
/// cannot parse one selector, so a mistake must not cost many others.
const MAX_JOINED: usize = 64;

/// Join hiding rules with the same trigger. Every hiding rule stands
/// between the same block and exception rules as before: rules only move
/// within an unbroken run of hiding rules, where order has no meaning.
pub(super) fn merge_hiding(rules: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(rules.len());
    // Trigger -> the rule in `out` that still takes selectors, and how many
    // it holds.
    let mut open: HashMap<String, (usize, usize)> = HashMap::new();
    for rule in rules {
        let Some(selector) = hiding_selector(&rule) else {
            open.clear();
            out.push(rule);
            continue;
        };
        if !is_plain(selector) {
            out.push(rule);
            continue;
        }
        let trigger = rule["trigger"].to_string();
        let joined = open.get_mut(&trigger).is_some_and(|(at, count)| {
            let Some(Value::String(list)) = out
                .get_mut(*at)
                .and_then(|r| r.pointer_mut("/action/selector"))
            else {
                return false;
            };
            if *count >= MAX_JOINED {
                return false;
            }
            list.push_str(", ");
            list.push_str(selector);
            *count += 1;
            true
        });
        if !joined {
            open.insert(trigger, (out.len(), 1));
            out.push(rule);
        }
    }
    out
}

fn hiding_selector(rule: &Value) -> Option<&str> {
    let action = rule.get("action")?;
    if action.get("type")?.as_str()? != "css-display-none" {
        return None;
    }
    action.get("selector")?.as_str()
}

/// Whether every CSS parser accepts the selector: only tag, class and id
/// names, descendants and children. Anything else keeps a rule of its own.
fn is_plain(selector: &str) -> bool {
    let compound = |part: &str| {
        let mut names = part.split(['.', '#']);
        // Before the first `.` or `#`: a tag name, or nothing.
        let tag = names.next().unwrap_or_default();
        !part.is_empty() && (tag.is_empty() || is_name(tag)) && names.all(is_name)
    };
    let mut expects_part = true;
    for part in selector.split_ascii_whitespace() {
        if part == ">" {
            if expects_part {
                return false;
            }
            expects_part = true;
        } else if compound(part) {
            expects_part = false;
        } else {
            return false;
        }
    }
    !expects_part
}

/// A CSS identifier in ASCII, without escapes.
fn is_name(name: &str) -> bool {
    let first = name.strip_prefix('-').unwrap_or(name);
    first.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hide(selector: &str, trigger: &Value) -> Value {
        json!({"action": {"type": "css-display-none", "selector": selector}, "trigger": trigger})
    }

    #[test]
    fn hiding_rules_for_the_same_pages_become_one() {
        let all = json!({"url-filter": ".*"});
        let one = json!({"url-filter": ".*", "if-domain": ["*a.example"]});
        let merged = merge_hiding(vec![
            hide("#ad", &all),
            hide(".x", &one),
            hide("div.ad > .y", &all),
        ]);
        assert_eq!(merged, [hide("#ad, div.ad > .y", &all), hide(".x", &one)]);
    }

    #[test]
    fn a_selector_webkit_may_refuse_stays_alone() {
        let all = json!({"url-filter": ".*"});
        for odd in [
            ".a:has(b)",
            "[id^=\"ad\"]",
            ".1st",
            "#-1",
            "> .a",
            ".a >",
            ".a > > .b",
            ".a, .b",
            "..a",
            "",
        ] {
            let rules = vec![hide("#ad", &all), hide(odd, &all)];
            assert_eq!(merge_hiding(rules.clone()), rules, "{odd}");
        }
    }

    #[test]
    fn hiding_rules_never_move_past_an_exception() {
        let all = json!({"url-filter": ".*"});
        let allow = json!({"action": {"type": "ignore-previous-rules"}, "trigger": all});
        let rules = vec![hide("#a", &all), allow, hide("#b", &all)];
        assert_eq!(merge_hiding(rules.clone()), rules);
    }

    #[test]
    fn one_rule_holds_a_limited_number_of_selectors() {
        let all = json!({"url-filter": ".*"});
        let rules = (0..=MAX_JOINED).map(|i| hide(&format!(".a{i}"), &all));
        assert_eq!(merge_hiding(rules.collect()).len(), 2);
    }
}
