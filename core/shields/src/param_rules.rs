//! `$removeparam` rules: tracking parameters that filter lists strip from
//! page addresses (ADR 0017).
//!
//! Lists such as AdGuard URL Tracking and uBlock filters carry hundreds of
//! `$removeparam=` rules, for parameters the built-in link cleaning
//! (`pb_privacy::clean_url`) does not know, often scoped to one site.
//! Only those lines are parsed, into a small engine of their own, so every
//! blocking strategy can use them: WebKit content rules cannot rewrite a
//! URL, so the core cleans page addresses itself before they load.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;

use crate::{FilterList, MAX_URL_BYTES};

/// Most `$removeparam` lines kept from all lists together.
pub const MAX_PARAM_RULES: usize = 10_000;

/// The `$removeparam` rules of a rule set.
pub struct ParamRules {
    engine: Engine,
    rules: usize,
}

impl ParamRules {
    /// Build from the same lists the blocking rules come from. Only
    /// network lines with a `removeparam=` option are parsed (and their
    /// `badfilter` lines); everything else is skipped.
    pub fn new(lists: &[FilterList]) -> Self {
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::NetworkOnly,
            ..ParseOptions::default()
        };
        let mut rules = 0;
        for list in lists {
            let mut text = String::new();
            for line in list.text().lines().filter(|l| is_param_rule(l)) {
                if rules == MAX_PARAM_RULES {
                    break;
                }
                text.push_str(line.trim());
                text.push('\n');
                rules += 1;
            }
            if !text.is_empty() {
                set.add_filter_list(text, opts);
            }
        }
        Self {
            engine: Engine::new_with_filter_set(set),
            rules,
        }
    }

    /// Number of `$removeparam` lines given to the parser (a few may
    /// still be refused by it, such as regex or negated parameters).
    pub fn rule_count(&self) -> usize {
        self.rules
    }

    /// `page_url` without the parameters the rules remove, when any
    /// apply; `None` otherwise. `source_url` is the page the navigation
    /// came from (empty for the address bar). Only `http(s)` addresses up
    /// to [`MAX_URL_BYTES`] are cleaned: a longer one is left whole rather
    /// than cut.
    pub fn clean(&self, page_url: &str, source_url: &str) -> Option<String> {
        if self.rules == 0
            || page_url.len() > MAX_URL_BYTES
            || source_url.len() > MAX_URL_BYTES
            || !page_url.contains('?')
            || !(page_url.starts_with("https://") || page_url.starts_with("http://"))
        {
            return None;
        }
        let source = if source_url.is_empty() {
            page_url
        } else {
            source_url
        };
        let req = Request::new(page_url, source, "document", "GET").ok()?;
        self.engine
            .check_network_request(&req)
            .rewritten_url
            .filter(|u| u != page_url)
    }
}

impl std::fmt::Debug for ParamRules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ParamRules(rules: {})", self.rules)
    }
}

/// A network rule (not a comment or cosmetic rule) with a `removeparam=`
/// option. Cheap: no allocation.
fn is_param_rule(line: &str) -> bool {
    let line = line.trim();
    if line.starts_with('!') || line.starts_with('[') || line.contains("##") || line.contains("#@#")
    {
        return false;
    }
    line.rsplit_once('$').is_some_and(|(_, opts)| {
        opts.split(',')
            .any(|o| o.trim().starts_with("removeparam="))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> ParamRules {
        ParamRules::new(&[FilterList::new(text).unwrap()])
    }

    #[test]
    fn listed_parameters_are_removed_and_others_kept() {
        let r = rules("$removeparam=gad_source\n||shop.example^$removeparam=ref_src\n");
        assert_eq!(r.rule_count(), 2);
        assert_eq!(
            r.clean("https://a.example/p?gad_source=1&id=7#top", "")
                .as_deref(),
            Some("https://a.example/p?id=7#top")
        );
        assert_eq!(
            r.clean("https://shop.example/x?ref_src=tw", "").as_deref(),
            Some("https://shop.example/x")
        );
        // Scoped to its site.
        assert_eq!(r.clean("https://other.example/x?ref_src=tw", ""), None);
        assert_eq!(r.clean("https://a.example/p?id=7", ""), None);
        assert_eq!(r.clean("https://a.example/p", ""), None);
    }

    #[test]
    fn badfilter_disables_a_param_rule() {
        let r = rules("$removeparam=gad_source\n$removeparam=gad_source,badfilter\n");
        assert_eq!(r.clean("https://a.example/?gad_source=1", ""), None);
    }

    #[test]
    fn only_param_rules_are_parsed() {
        let r = rules(
            "! removeparam=x comment\n||ads.example^\nexample.com##.removeparam=x\n@@||a.example^\n",
        );
        assert_eq!(r.rule_count(), 0);
        assert_eq!(r.clean("https://a.example/?x=1", ""), None);
    }

    #[test]
    fn long_and_non_web_addresses_are_left_whole() {
        let r = rules("$removeparam=gad_source\n");
        let long = format!(
            "https://a.example/?gad_source=1&p={}",
            "x".repeat(MAX_URL_BYTES)
        );
        assert_eq!(r.clean(&long, ""), None);
        assert_eq!(r.clean("ftp://a.example/?gad_source=1", ""), None);
        assert_eq!(r.clean("not a url?gad_source=1", ""), None);
    }

    #[test]
    fn the_rule_count_is_bounded() {
        let text: String = (0..MAX_PARAM_RULES + 5)
            .map(|i| format!("$removeparam=p{i}\n"))
            .collect();
        assert_eq!(rules(&text).rule_count(), MAX_PARAM_RULES);
    }

    #[test]
    fn debug_output_hides_rules() {
        assert_eq!(
            format!("{:?}", rules("$removeparam=secret\n")),
            "ParamRules(rules: 1)"
        );
    }
}
