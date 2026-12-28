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
//! - `badfilter` is resolved here, across all lists, for every rule it
//!   could confuse once redirect options are gone: a `badfilter` for a
//!   redirect rule disables exactly that rule (resource included), and a
//!   plain `badfilter` whose target looks like a rewritten redirect rule
//!   disables only the plain rules, as it does per request.
//!
//! The property test in `tests/properties.rs` checks that the matcher and
//! the WebKit rules block the same requests for all of these forms.

use std::collections::HashSet;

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
/// disables a rule of another list).
struct Plan {
    /// Redirect rules disabled by a `badfilter` (full key).
    disabled_redirects: HashSet<String>,
    /// Plain rules disabled by a `badfilter` whose target looks like a
    /// rewritten redirect rule: resolved here so the badfilter line can go
    /// and the rewritten rule survives.
    disabled_plain: HashSet<String>,
}

impl Plan {
    fn new(texts: &[String]) -> Self {
        let lines = || texts.iter().flat_map(|t| t.lines()).filter_map(Line::parse);
        let disabled_redirects: HashSet<String> = lines()
            .filter(|l| l.badfilter && l.redirect)
            .map(|l| l.key())
            .collect();
        let rewritten: HashSet<String> = lines()
            .filter(|l| l.redirect && !l.badfilter && !disabled_redirects.contains(&l.key()))
            .filter(|l| l.keeps_blocking())
            .map(|l| l.rewritten_key())
            .collect();
        let disabled_plain = lines()
            .filter(|l| l.badfilter && !l.redirect)
            .map(|l| l.key())
            .filter(|k| rewritten.contains(k))
            .collect();
        Self {
            disabled_redirects,
            disabled_plain,
        }
    }

    fn rewrite(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for line in text.lines() {
            match Line::parse(line) {
                Some(l) if !self.keep(&l) => continue,
                Some(l) if l.redirect => out.push_str(&l.rewritten()),
                // Lines without a redirect stay exactly as written.
                _ => out.push_str(line),
            }
            out.push('\n');
        }
        out
    }

    fn keep(&self, l: &Line<'_>) -> bool {
        if l.redirect {
            !l.badfilter && !self.disabled_redirects.contains(&l.key()) && l.keeps_blocking()
        } else if self.disabled_plain.is_empty() {
            true
        } else {
            // The badfilter line itself and the plain rules it targets.
            !self.disabled_plain.contains(&l.key())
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

    /// Identifies a rule for `badfilter`: pattern and options (redirect
    /// resource included), in any order.
    fn key(&self) -> String {
        let mut opts = self.opts.clone();
        opts.sort_unstable();
        format!("{}${}", self.pattern, opts.join(","))
    }

    /// The key of the rule as WebKit gets it.
    fn rewritten_key(&self) -> String {
        let mut opts: Vec<&str> = self
            .opts
            .iter()
            .copied()
            .filter(|o| !Self::is_redirect_opt(o))
            .collect();
        opts.sort_unstable();
        format!("{}${}", self.pattern, opts.join(","))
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
    fn lists_without_redirects_are_untouched() {
        let lists = vec!["||a.example^\n||a.example^$badfilter\n".to_owned()];
        assert_eq!(redirects_as_blocks(lists.clone()), lists);
    }
}
