//! `$removeparam` rules: tracking parameters that filter lists strip from
//! page addresses (ADR 0017).
//!
//! Lists such as AdGuard URL Tracking and uBlock filters carry hundreds of
//! `$removeparam=` rules, for parameters the built-in link cleaning
//! (`pb_privacy::clean_url`) does not know, often scoped to one site.
//! Only those lines are parsed, into a small engine of their own, so every
//! blocking strategy can use them: WebKit content rules cannot rewrite a
//! URL, so the core cleans page addresses itself before they load.

use std::collections::HashSet;

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;

use crate::{FilterList, MAX_URL_BYTES};

/// Most `$removeparam` lines kept from all lists together, for each kind
/// (rules, their `badfilter` lines, exceptions), so a long list of one
/// kind cannot push out another.
pub const MAX_PARAM_RULES: usize = 10_000;

/// The `$removeparam` rules of a rule set, with their exceptions.
///
/// `adblock-rust` refuses `@@...$removeparam=x` exceptions and never
/// consults exceptions when removing parameters, so exceptions get
/// engines of their own here:
/// - `@@...$removeparam=x` keeps `x` where it applies (`keep`);
/// - a bare `@@...$removeparam` leaves the whole address alone there
///   (`skip`).
pub struct ParamRules {
    remove: Engine,
    keep: Engine,
    skip: Engine,
    rules: usize,
}

/// One kind of line, collected under its own bound.
#[derive(Default)]
struct Kind {
    text: String,
    count: usize,
}

impl Kind {
    fn push(&mut self, line: &str) {
        if self.count < MAX_PARAM_RULES {
            self.text.push_str(line);
            self.text.push('\n');
            self.count += 1;
        }
    }

    fn engine(self) -> Engine {
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::NetworkOnly,
            ..ParseOptions::default()
        };
        if !self.text.is_empty() {
            set.add_filter_list(self.text, opts);
        }
        Engine::new_with_filter_set(set)
    }
}

impl ParamRules {
    /// Build from the same lists the blocking rules come from. Only
    /// network lines with a `removeparam` option are parsed; everything
    /// else is skipped.
    pub fn new(lists: &[FilterList]) -> Self {
        let mut rules = Kind::default();
        let mut badfilters = Kind::default();
        let mut keep = Kind::default();
        let mut skip = Kind::default();
        for list in lists {
            for line in list.text().lines() {
                let Some(line) = ParamLine::parse(line) else {
                    continue;
                };
                match line {
                    ParamLine::Rule(l) if has_option(l, "badfilter") => badfilters.push(l),
                    ParamLine::Rule(l) => rules.push(l),
                    ParamLine::Keep(l) => keep.push(&l),
                    ParamLine::Skip(l) => skip.push(&l),
                }
            }
        }
        let count = rules.count;
        // `badfilter` lines must sit in the same engine as their targets.
        rules.text.push_str(&badfilters.text);
        Self {
            remove: rules.engine(),
            keep: keep.engine(),
            skip: skip.engine(),
            rules: count,
        }
    }

    /// Number of `$removeparam` rules given to the parser (a few may
    /// still be refused by it, such as regex or negated parameters).
    pub fn rule_count(&self) -> usize {
        self.rules
    }

    /// `page_url` without the parameters the rules remove, when any
    /// apply; `None` otherwise. `source_url` is the page the navigation
    /// came from (empty for the address bar). Only the query changes,
    /// never the path or fragment. Only `http(s)` addresses up to
    /// [`MAX_URL_BYTES`] are cleaned: a longer one is left whole rather
    /// than cut.
    pub fn clean(&self, page_url: &str, source_url: &str) -> Option<String> {
        let query_at = page_url.find('?')?;
        if self.rules == 0
            || page_url.len() > MAX_URL_BYTES
            || source_url.len() > MAX_URL_BYTES
            || page_url.find('#').is_some_and(|h| h < query_at)
            || !is_web(page_url)
        {
            return None;
        }
        let source = if source_url.is_empty() {
            page_url
        } else {
            source_url
        };
        let req = Request::new(page_url, source, "document", "GET").ok()?;
        let removed = self.remove.check_network_request(&req).rewritten_url?;
        if self.skip.check_network_request(&req).should_block() {
            return None;
        }
        let mut drop = removed_keys(page_url, &removed);
        if let Some(kept) = self.keep.check_network_request(&req).rewritten_url {
            let excepted = removed_keys(page_url, &kept);
            drop.retain(|k| !excepted.contains(k));
        }
        if drop.is_empty() {
            return None;
        }
        Some(without_keys(page_url, query_at, &drop))
    }
}

impl std::fmt::Debug for ParamRules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ParamRules(rules: {})", self.rules)
    }
}

/// Whether the rule's options include `name` exactly.
fn has_option(line: &str, name: &str) -> bool {
    line.rsplit_once('$')
        .is_some_and(|(_, opts)| opts.split(',').any(|o| o.trim() == name))
}

fn is_web(url: &str) -> bool {
    let lower = |p: &str| {
        url.get(..p.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(p))
    };
    lower("https://") || lower("http://")
}

/// The query of `url` (between the first `?` and the next `#`).
fn query(url: &str) -> &str {
    let Some((_, rest)) = url.split_once('?') else {
        return "";
    };
    rest.split_once('#').map_or(rest, |(q, _)| q)
}

/// Keys whose `key=value` pairs (non-empty value) are in `before` and not
/// in `after`: what a removal took out, the way `adblock-rust` removes.
/// Linear in the query: one set of `after`'s pairs, one pass over
/// `before`.
fn removed_keys<'a>(before: &'a str, after: &str) -> HashSet<&'a str> {
    let kept: HashSet<&str> = query(after).split('&').collect();
    query(before)
        .split('&')
        .filter(|p| !kept.contains(p))
        .filter_map(|p| p.split_once('='))
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, _)| k)
        .collect()
}

/// `url` without the `key=value` pairs (non-empty value) for `keys`.
fn without_keys(url: &str, query_at: usize, keys: &HashSet<&str>) -> String {
    let rest = &url[query_at + 1..];
    let (q, fragment) = match rest.find('#') {
        Some(h) => (&rest[..h], &rest[h..]),
        None => (rest, ""),
    };
    let kept: Vec<&str> = q
        .split('&')
        .filter(|p| match p.split_once('=') {
            Some((k, v)) => v.is_empty() || !keys.contains(k),
            None => true,
        })
        .collect();
    let mut out = String::with_capacity(url.len());
    out.push_str(&url[..query_at]);
    if !kept.is_empty() && kept != [""] {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    out.push_str(fragment);
    out
}

/// A list line that matters here.
enum ParamLine<'a> {
    /// A `$removeparam=` rule or its `badfilter`, as written.
    Rule(&'a str),
    /// `@@...$removeparam=x`, rewritten as the rule it exempts.
    Keep(String),
    /// A bare `@@...$removeparam`, rewritten as a document match.
    Skip(String),
}

impl<'a> ParamLine<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let line = line.trim();
        if line.starts_with('!')
            || line.starts_with('[')
            || line.contains("##")
            || line.contains("#@#")
        {
            return None;
        }
        let (pattern, opts) = line.rsplit_once('$')?;
        let has = |name: &str| opts.split(',').any(|o| o.trim() == name);
        let has_value = opts
            .split(',')
            .any(|o| o.trim().starts_with("removeparam="));
        let Some(exempt) = pattern.strip_prefix("@@") else {
            return has_value.then_some(Self::Rule(line));
        };
        if has_value {
            return Some(Self::Keep(format!("{exempt}${opts}")));
        }
        if has("removeparam") {
            let rest: Vec<&str> = opts
                .split(',')
                .map(str::trim)
                .filter(|o| *o != "removeparam")
                .chain(["document"])
                .collect();
            return Some(Self::Skip(format!("{exempt}${}", rest.join(","))));
        }
        None
    }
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
    fn exceptions_keep_their_parameter_or_the_whole_address() {
        let r = rules(
            "$removeparam=gad_source\n$removeparam=ref\n\
             @@||pay.example^$removeparam=ref\n@@||login.example^$removeparam\n",
        );
        assert_eq!(
            r.clean("https://pay.example/?gad_source=1&ref=2", "")
                .as_deref(),
            Some("https://pay.example/?ref=2")
        );
        assert_eq!(
            r.clean("https://login.example/?gad_source=1&ref=2", ""),
            None
        );
        assert_eq!(
            r.clean("https://news.example/?gad_source=1&ref=2", "")
                .as_deref(),
            Some("https://news.example/")
        );
    }

    #[test]
    fn a_question_mark_in_the_fragment_is_not_a_query() {
        let r = rules("$removeparam=gad_source\n");
        assert_eq!(r.clean("https://a.example/#/r?gad_source=1", ""), None);
        assert_eq!(
            r.clean("https://a.example/?gad_source=1&x=1#/r?gad_source=1", "")
                .as_deref(),
            Some("https://a.example/?x=1#/r?gad_source=1")
        );
    }

    #[test]
    fn rules_can_depend_on_the_page_navigated_from() {
        let r = rules("$removeparam=src,domain=news.example\n");
        assert_eq!(
            r.clean("https://shop.example/?src=n", "https://news.example/")
                .as_deref(),
            Some("https://shop.example/")
        );
        assert_eq!(
            r.clean("https://shop.example/?src=n", "https://other.example/"),
            None
        );
    }

    #[test]
    fn badfilters_past_the_rule_cap_still_apply() {
        let mut text: String = (0..MAX_PARAM_RULES)
            .map(|i| format!("$removeparam=p{i}\n"))
            .collect();
        text.push_str("$removeparam=p1,badfilter\n");
        let r = rules(&text);
        assert_eq!(r.clean("https://a.example/?p1=x", ""), None);
        assert_eq!(
            r.clean("https://a.example/?p2=x", "").as_deref(),
            Some("https://a.example/")
        );
    }

    #[test]
    fn a_pattern_containing_badfilter_is_an_ordinary_rule() {
        let r = rules("||badfilter.example^$removeparam=x\n");
        assert_eq!(r.rule_count(), 1);
        assert!(r.clean("https://badfilter.example/?x=1", "").is_some());
    }

    #[test]
    fn upper_case_schemes_are_cleaned_too() {
        let r = rules("$removeparam=gad_source\n");
        assert!(r.clean("HTTPS://a.example/?gad_source=1", "").is_some());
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
