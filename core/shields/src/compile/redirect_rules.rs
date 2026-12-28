//! Redirect rules for engines that cannot serve a stand-in (ADR 0014).
//!
//! WebKit content rules have no redirect action, and `adblock-rust`'s
//! converter drops every rule with a `redirect=` option (or its
//! `rewrite=` alias), which would let those requests through. This
//! rewrites the lists so each line means for WebKit what it means for
//! blocking on per-request engines:
//! - redirect block rules lose the redirect option and stay block rules;
//! - `redirect-rule=` block rules are dropped (they never block alone),
//!   unless `important` (then they block);
//! - redirect exceptions of any kind lose the option and stay exceptions
//!   (`adblock-rust` also treats them as network exceptions);
//! - `badfilter` is resolved here, across all lists and by
//!   `adblock-rust`'s own rule ids, for every rule it could confuse once
//!   redirect options are gone: a `badfilter` for a redirect rule
//!   disables exactly that rule (resource included), and a plain
//!   `badfilter` whose target matches a rewritten redirect rule disables
//!   only the plain rules, as it does per request.
//!
//! The property test in `tests/properties.rs` checks that the matcher and
//! the WebKit rules block the same requests for all of these forms.

use std::collections::HashSet;

use adblock::filters::network::NetworkFilter;
use adblock::lists::ParseOptions;

/// Rewrite every list. Lists without redirect options are returned as
/// they are, unless a `badfilter` elsewhere needs resolving in them.
pub(crate) fn redirects_as_blocks(texts: Vec<String>) -> Vec<String> {
    let has_redirects = |t: &String| t.contains("redirect") || t.contains("rewrite=");
    if !texts.iter().any(has_redirects) {
        return texts;
    }
    let plan = Plan::new(&texts);
    texts.into_iter().map(|t| plan.rewrite(&t)).collect()
}

/// What to drop, decided over all lists first (a fix list usually
/// disables a rule of another list). Rules are identified the way
/// `adblock-rust` identifies them for `badfilter` (its own filter id,
/// which ignores option order, aliases and case), so this agrees with the
/// per-request matcher.
struct Plan {
    /// Ids of every `badfilter` line's target.
    badfiltered: HashSet<u64>,
    /// Plain rules (and their `badfilter` lines) to drop here: the target
    /// matches a rewritten redirect rule, so leaving the `badfilter` to the
    /// converter would disable that rule too.
    disabled_plain: HashSet<u64>,
}

/// `adblock-rust`'s id of a network rule, `badfilter` ignored.
fn rule_id(line: &str) -> Option<u64> {
    // `adblock-rust` trims each line before parsing it.
    NetworkFilter::parse(line.trim(), false, ParseOptions::default())
        .ok()
        .map(|f| f.get_id())
}

impl Plan {
    fn new(texts: &[String]) -> Self {
        if !texts.iter().any(|t| t.contains("badfilter")) {
            return Self {
                badfiltered: HashSet::new(),
                disabled_plain: HashSet::new(),
            };
        }
        // Parse each relevant line once: `rule_id` runs the full rule
        // parser, so its result is kept for the three passes below.
        let lines: Vec<(Line<'_>, Option<u64>)> = texts
            .iter()
            .flat_map(|t| t.lines())
            .filter_map(|raw| {
                let l = Line::parse(raw)?;
                (l.badfilter || l.redirect).then(|| {
                    let id = rule_id(raw);
                    (l, id)
                })
            })
            .collect();
        let badfiltered: HashSet<u64> = lines
            .iter()
            .filter(|(l, _)| l.badfilter)
            .filter_map(|(_, id)| *id)
            .collect();
        let rewritten: HashSet<u64> = lines
            .iter()
            .filter(|(l, _)| l.redirect && !l.badfilter && l.keeps_blocking())
            .filter(|(_, id)| id.is_none_or(|id| !badfiltered.contains(&id)))
            .filter_map(|(l, _)| rule_id(&l.rewritten()))
            .collect();
        let disabled_plain = lines
            .iter()
            .filter(|(l, _)| l.badfilter && !l.redirect)
            .filter_map(|(_, id)| *id)
            .filter(|id| rewritten.contains(id))
            .collect();
        Self {
            badfiltered,
            disabled_plain,
        }
    }

    fn rewrite(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for line in text.lines() {
            match Line::parse(line) {
                Some(l) if !self.keep(line, &l) => continue,
                Some(l) if l.redirect => out.push_str(&l.rewritten()),
                // Lines without a redirect stay exactly as written.
                _ => out.push_str(line),
            }
            out.push('\n');
        }
        out
    }

    fn keep(&self, raw: &str, l: &Line<'_>) -> bool {
        if l.redirect {
            let disabled = !self.badfiltered.is_empty()
                && rule_id(raw).is_some_and(|id| self.badfiltered.contains(&id));
            !l.badfilter && !disabled && l.keeps_blocking()
        } else if self.disabled_plain.is_empty() {
            true
        } else {
            // The badfilter line itself and the plain rules it targets.
            rule_id(raw).is_none_or(|id| !self.disabled_plain.contains(&id))
        }
    }
}

/// A network rule, split into pattern and options.
struct Line<'a> {
    /// Everything before the options, `@@` included.
    pattern: &'a str,
    /// Options other than `badfilter`, trimmed, in their order.
    opts: Vec<&'a str>,
    badfilter: bool,
    /// Has a `redirect=`, `rewrite=` or `redirect-rule=` option.
    redirect: bool,
    /// Its redirect is only a `redirect-rule=`.
    rule_only: bool,
}

impl<'a> Line<'a> {
    /// `None` for comments, cosmetic and HTML rules (kept as they are).
    fn parse(line: &'a str) -> Option<Self> {
        let line = line.trim();
        let is_other = ["##", "#@#", "#$#", "#?#", "#%#", "$$"]
            .iter()
            .any(|m| line.contains(m));
        if is_other || line.is_empty() || line.starts_with(['!', '[']) {
            return None;
        }
        let (pattern, opts) = line.rsplit_once('$').unwrap_or((line, ""));
        let mut l = Self {
            pattern,
            opts: Vec::new(),
            badfilter: false,
            redirect: false,
            rule_only: false,
        };
        let mut plain_redirect = false;
        for o in opts.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            match o.split('=').next().unwrap_or_default() {
                "badfilter" => {
                    l.badfilter = true;
                    continue;
                }
                "redirect" | "rewrite" => plain_redirect = true,
                "redirect-rule" => l.rule_only = true,
                _ => {}
            }
            l.opts.push(o);
        }
        l.redirect = plain_redirect || l.rule_only;
        l.rule_only &= !plain_redirect;
        Some(l)
    }

    fn is_redirect_opt(o: &str) -> bool {
        matches!(
            o.split('=').next().unwrap_or_default(),
            "redirect" | "rewrite" | "redirect-rule"
        )
    }

    /// Whether the rule blocks (or excepts) on its own once the redirect
    /// is gone: a `redirect-rule=` block rule does not, unless important.
    fn keeps_blocking(&self) -> bool {
        !self.rule_only || self.pattern.starts_with("@@") || self.opts.contains(&"important")
    }

    /// The line for WebKit: the pattern with the non-redirect options.
    fn rewritten(&self) -> String {
        let opts: Vec<&str> = self
            .opts
            .iter()
            .copied()
            .filter(|o| !Self::is_redirect_opt(o))
            .collect();
        let mut out = self.pattern.to_owned();
        if !opts.is_empty() {
            out.push('$');
            out.push_str(&opts.join(","));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> String {
        redirects_as_blocks(vec![text.to_owned()]).remove(0)
    }

    #[test]
    fn redirect_lines_are_rewritten_for_blocking() {
        let out = one("||cdn.test/a.js$redirect-rule=noop.js
@@||ok.test^$redirect=noop.js,domain=a.test
@@||ok2.test^$redirect-rule=noop.js
||ads.example^$script,redirect=noop.js,third-party
||ads.example^$redirect=noop.js
||rw.example^$script,rewrite=abp-resource:blank-js
||imp.example^$redirect-rule=noop.js,important
news.test##.ad
! redirect=noop.js
");
        assert_eq!(
            out,
            "@@||ok.test^$domain=a.test
@@||ok2.test^
||ads.example^$script,third-party
||ads.example^
||rw.example^$script
||imp.example^$important
news.test##.ad
! redirect=noop.js
"
        );
    }

    #[test]
    fn a_redirect_badfilter_disables_only_the_rule_with_that_resource() {
        let out = one("||a.example^$redirect=a.js
||a.example^$redirect=b.js
||a.example^$redirect=b.js,badfilter
");
        assert_eq!(out, "||a.example^\n");
    }

    #[test]
    fn a_plain_badfilter_spares_a_redirect_rule_with_the_same_pattern() {
        let out = one("||a.example^$redirect=noop.js
||a.example^
||a.example^$badfilter
");
        // Per request, the plain rule is disabled and the redirect rule
        // still blocks; WebKit gets just the rewritten redirect rule.
        assert_eq!(out, "||a.example^\n");
    }

    #[test]
    fn a_plain_badfilter_for_another_rule_is_left_to_the_converter() {
        let out = one("||a.example^$redirect=noop.js
||b.example^
||b.example^$badfilter
");
        assert_eq!(out, "||a.example^\n||b.example^\n||b.example^$badfilter\n");
    }

    #[test]
    fn badfilter_is_resolved_across_lists() {
        let out = redirects_as_blocks(vec![
            "||a.example^$script,redirect=noop.js\n".to_owned(),
            "||a.example^$redirect=noop.js,script,badfilter\n".to_owned(),
        ]);
        assert_eq!(out, vec![String::new(), String::new()]);
    }

    #[test]
    fn many_lists_with_comments_and_cosmetics_resolve_like_one() {
        // The plan parses only badfilter and redirect lines; everything
        // else passes through untouched however many lists there are.
        let lists = vec![
            "! title\nnews.test##.ad\n||a.example^$redirect=noop.js\n".to_owned(),
            "||b.example^\n||b.example^$redirect=noop.js,badfilter\n".to_owned(),
            "||b.example^$redirect=noop.js\n||c.example^$badfilter\n".to_owned(),
        ];
        assert_eq!(
            redirects_as_blocks(lists),
            vec![
                "! title\nnews.test##.ad\n||a.example^\n".to_owned(),
                "||b.example^\n".to_owned(),
                "||c.example^$badfilter\n".to_owned(),
            ]
        );
    }

    #[test]
    fn lists_without_redirects_are_untouched() {
        let lists = vec!["||a.example^\n||a.example^$badfilter\n".to_owned()];
        assert_eq!(redirects_as_blocks(lists.clone()), lists);
    }

    #[test]
    fn regression_badfilter_spellings_match_like_the_matcher() {
        for (rule, plain_badfilter) in [
            (
                "||a.example^$third-party,redirect=noop.js",
                "||a.example^$3p,badfilter",
            ),
            (
                "||a.example^$domain=n.example|m.example,redirect=noop.js",
                "||a.example^$domain=m.example|n.example,badfilter",
            ),
            ("||a.example^$redirect=noop.js", "||A.example^$badfilter"),
        ] {
            let out = one(&format!("{rule}\n{plain_badfilter}\n"));
            // The plain badfilter targets the rewritten rule's form: it is
            // resolved here and the redirect rule keeps blocking.
            assert_eq!(out.lines().count(), 1, "{out}");
            assert!(!out.contains("badfilter"), "{out}");
        }
    }

    #[test]
    fn a_redirect_badfilter_with_an_alias_disables_its_rule() {
        let out = one(
            "||a.example^$3p,redirect=noop.js\n||a.example^$redirect=noop.js,third-party,badfilter\n",
        );
        assert_eq!(out, "");
    }

    #[test]
    fn regression_a_badfilter_with_surrounding_whitespace_is_resolved() {
        for badfilter in [
            "||a.example^$badfilter ",
            "  ||a.example^$badfilter",
            "\t||a.example^$badfilter\t",
        ] {
            let out = one(&format!("||a.example^$redirect=noop.js\n{badfilter}\n"));
            assert_eq!(out, "||a.example^\n", "{badfilter:?}");
        }
    }
}
