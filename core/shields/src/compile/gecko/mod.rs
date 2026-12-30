//! Compiler for GeckoView: `declarativeNetRequest` (DNR) rules for the
//! browser's built-in extension (ADR 0019).
//!
//! DNR's `urlFilter` uses the same pattern syntax as Adblock Plus network
//! rules (`||`, `|`, `^`, `*`), so each network rule maps to one DNR rule
//! without a regex. Exceptions become `allow` rules at a higher priority,
//! `$important` block rules a higher one still, and the user's per-site
//! exceptions the highest. Rules DNR cannot express (cosmetic rules,
//! `csp=`, `removeparam=`, popups and the like) are left out: cosmetics,
//! scriptlets and link cleaning reach Gecko through the core instead.

use std::collections::HashSet;

use pb_ports::{RuleFormat, RulePayload};
use serde_json::{Map, Value, json};

use super::redirect_rules::redirects_as_blocks;
use crate::list::check_count;
use crate::{Error, FilterList, SiteExceptions};
pub(crate) use options::split_options;
use options::{badfilter_target, normalized, parse_options};

mod options;
#[cfg(test)]
mod tests;

/// Most rules in one compiled list. Gecko's DNR limits are preferences
/// (`extensions.dnr.*`) that the shell raises for its built-in extension;
/// this bound keeps the payload and the engine's memory in check.
pub const MAX_GECKO_RULES: usize = 300_000;

/// Most `regexFilter` rules, Gecko's `MAX_NUMBER_OF_REGEX_RULES` default.
/// Further regex rules are left out.
pub const MAX_GECKO_REGEX_RULES: usize = 1_000;

/// Id of the rule [`append_site_exceptions`] adds; list rules start after it.
const SITE_EXCEPTION_ID: u64 = 1;

/// Priorities: a higher one wins, so exceptions beat blocks, `important`
/// blocks beat exceptions, and the user's choice beats everything.
const BLOCK: u64 = 1;
const ALLOW: u64 = 2;
const IMPORTANT: u64 = 3;
const USER: u64 = 4;

/// Compile the network rules of `lists` into one DNR rule list (a JSON
/// array). Deterministic: the same lists always give the same bytes.
pub(crate) fn compile(lists: Vec<FilterList>) -> Result<RulePayload, Error> {
    check_count(&lists)?;
    let texts = redirects_as_blocks(lists.into_iter().map(FilterList::into_text).collect());
    let disabled: HashSet<String> = texts
        .iter()
        .flat_map(|t| t.lines())
        .filter_map(badfilter_target)
        .collect();
    let mut seen = HashSet::new();
    let converted: Vec<Converted> = texts
        .iter()
        .flat_map(|t| t.lines())
        .map(str::trim)
        .filter(|line| !disabled.contains(&normalized(line)))
        .filter_map(convert)
        // Deduplicated first, so a repeated regex takes one slot.
        .filter(|rule| seen.insert(rule.value.to_string()))
        .collect();
    // Regex slots go to exceptions first: a dropped exception blocks too
    // much, a dropped block rule only too little.
    let regex_exceptions = converted.iter().filter(|r| r.regex && r.allows).count();
    let mut block_slots = MAX_GECKO_REGEX_RULES.saturating_sub(regex_exceptions);
    let mut allow_slots = MAX_GECKO_REGEX_RULES;
    let mut rules: Vec<Value> = Vec::with_capacity(converted.len());
    for rule in converted {
        if rule.regex {
            let slots = if rule.allows {
                &mut allow_slots
            } else {
                &mut block_slots
            };
            if *slots == 0 {
                continue;
            }
            *slots -= 1;
        }
        rules.push(rule.value);
    }
    let limit = MAX_GECKO_RULES - 1;
    if rules.len() > limit {
        return Err(Error::TooManyRules {
            count: rules.len(),
            limit,
        });
    }
    for (n, rule) in (SITE_EXCEPTION_ID + 1..).zip(rules.iter_mut()) {
        if let Value::Object(map) = rule {
            map.insert("id".into(), n.into());
        }
    }
    let bytes = serde_json::to_vec(&rules).map_err(|_| Error::CompileFailed)?;
    Ok(RulePayload {
        format: RuleFormat::GeckoExtension,
        bytes,
    })
}

/// Add the rule that turns shields off on the excepted sites (and their
/// subdomains): `allowAllRequests` for their pages at the top priority,
/// so every request those pages make loads.
pub(crate) fn append_site_exceptions(
    bytes: &[u8],
    exceptions: &SiteExceptions,
) -> Result<Vec<u8>, Error> {
    let body = bytes
        .strip_prefix(b"[")
        .and_then(|b| b.strip_suffix(b"]"))
        .ok_or(Error::CompileFailed)?;
    let hosts: Vec<&str> = exceptions
        .hosts()
        .iter()
        .map(String::as_str)
        .filter(|h| h.is_ascii())
        .collect();
    if hosts.is_empty() {
        return Ok(bytes.to_vec());
    }
    let rule = json!({
        "id": SITE_EXCEPTION_ID,
        "priority": USER,
        "action": { "type": "allowAllRequests" },
        "condition": {
            "requestDomains": hosts,
            // Only the top page: an excepted site framed by another site
            // stays filtered, as on WebKit and per-request engines.
            "resourceTypes": ["main_frame"],
        },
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

/// One converted rule; `regex` counts against [`MAX_GECKO_REGEX_RULES`].
struct Converted {
    value: Value,
    regex: bool,
    /// An `allow` or `allowAllRequests` rule.
    allows: bool,
}

/// A list line as a DNR rule, or `None` when DNR cannot express it (or it
/// is not a network rule).
fn convert(line: &str) -> Option<Converted> {
    if line.is_empty() || line.starts_with(['!', '[']) || is_cosmetic(line) {
        return None;
    }
    let (exception, body) = match line.strip_prefix("@@") {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let (pattern, opts) = split_options(body);
    let mut opts = parse_options(opts.unwrap_or(""), exception)?;
    let mut condition = Map::new();
    let mut regex = false;
    if let Some(inner) = pattern
        .strip_prefix('/')
        .and_then(|p| p.strip_suffix('/'))
        .filter(|p| !p.is_empty())
    {
        if !regex_accepted(inner) {
            return None;
        }
        condition.insert("regexFilter".into(), inner.into());
        regex = true;
    } else {
        // `adblock` refuses `match-case` without a regex; so does Gecko
        // here, so both engines block the same requests.
        if opts.match_case {
            return None;
        }
        let filter = url_filter(pattern)?;
        if let Some(f) = filter {
            condition.insert("urlFilter".into(), f.into());
        }
    }
    let has_filter = !condition.is_empty();
    if has_filter {
        condition.insert("isUrlFilterCaseSensitive".into(), opts.match_case.into());
    }
    if let Some(third) = opts.third_party {
        let t = if third { "thirdParty" } else { "firstParty" };
        condition.insert("domainType".into(), t.into());
    }
    let lists = [
        ("initiatorDomains", &opts.initiators),
        ("excludedInitiatorDomains", &opts.not_initiators),
        ("requestDomains", &opts.requests),
        ("excludedRequestDomains", &opts.not_requests),
    ];
    for (key, list) in lists {
        if !list.is_empty() {
            condition.insert(key.into(), json!(list));
        }
    }
    // A block rule must say what it blocks: no pattern and no domains
    // would block the whole web.
    if !exception && !has_filter && opts.initiators.is_empty() && opts.requests.is_empty() {
        return None;
    }
    let (action, priority) = if exception && opts.document {
        condition.insert("resourceTypes".into(), json!(["main_frame", "sub_frame"]));
        ("allowAllRequests", ALLOW)
    } else {
        if !opts.types.is_empty() {
            // `$all,~script`: the negation narrows the listed types.
            let not = std::mem::take(&mut opts.not_types);
            opts.types.retain(|t| !not.contains(t));
            if opts.types.is_empty() {
                return None;
            }
            condition.insert("resourceTypes".into(), json!(opts.types));
        } else if !opts.not_types.is_empty() {
            // Negated types never mean pages: without `main_frame` here,
            // DNR would match top-level navigation too.
            opts.not_types.push("main_frame");
            opts.not_types.sort_unstable();
            opts.not_types.dedup();
            condition.insert("excludedResourceTypes".into(), json!(opts.not_types));
        }
        match (exception, opts.important) {
            (true, _) => ("allow", ALLOW),
            (false, true) => ("block", IMPORTANT),
            (false, false) => ("block", BLOCK),
        }
    };
    let value = json!({
        "id": 0,
        "priority": priority,
        "action": { "type": action },
        "condition": condition,
    });
    Some(Converted {
        value,
        regex,
        allows: exception,
    })
}

/// Whether `adblock` reads the line as something other than a network
/// rule, by its own test: a line starting with `|` or `@@|` is always a
/// network rule; otherwise a `#` followed within four bytes by another
/// `#` makes it cosmetic, and `$$` (AdGuard HTML rules) unsupported.
pub(crate) fn is_cosmetic(line: &str) -> bool {
    if line.starts_with('|') || line.starts_with("@@|") {
        return false;
    }
    let b = line.as_bytes();
    let cosmetic = b.iter().position(|&c| c == b'#').is_some_and(|i| {
        let after = &b[i + 1..b.len().min(i + 5)];
        after.contains(&b'#')
    });
    cosmetic || line.contains("$$")
}

/// A DNR `urlFilter` for an ABP pattern: `Some(None)` when it matches every
/// URL (no filter), `None` when DNR cannot take it.
fn url_filter(pattern: &str) -> Option<Option<String>> {
    if !pattern.is_ascii() || pattern.contains(char::is_whitespace) {
        return None;
    }
    // DNR refuses `||*`; a leading wildcard means the same there, and
    // leading or trailing wildcards add nothing to a substring match.
    let p = if pattern.starts_with('|') {
        pattern
    } else {
        pattern.trim_start_matches('*')
    };
    // After a wildcard, `|` is plain text to `adblock` (it never matches a
    // URL), but an anchor to DNR: leave the rule out.
    if p.len() != pattern.len() && p.starts_with('|') {
        return None;
    }
    let p = match p.strip_prefix("||") {
        Some(rest) if rest.starts_with('*') => rest.trim_start_matches('*'),
        _ => p,
    };
    let p = p.trim_end_matches('*');
    if p.is_empty() || p == "|" || p == "||" {
        return Some(None);
    }
    Some(Some(p.to_ascii_lowercase()))
}

/// Whether a regex filter is one Gecko takes. Gecko refuses the whole
/// list for one bad regex, so each is checked here: ASCII, at most 1 KiB,
/// only syntax JavaScript's `RegExp` (which Gecko uses) and the `regex`
/// crate read the same way, and valid for the `regex` crate (so no
/// look-around or back-references, and it compiles quickly).
fn regex_accepted(re: &str) -> bool {
    re.is_ascii()
        && re.len() <= 1024
        && shared_regex_syntax(re)
        && regex::RegexBuilder::new(re)
            .size_limit(1 << 20)
            .build()
            .is_ok()
}

/// No inline flags or named groups (`(?` must be `(?:`), no POSIX
/// classes, and only escapes both engines read alike.
fn shared_regex_syntax(re: &str) -> bool {
    let b = re.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => {
                let Some(&next) = b.get(i + 1) else {
                    return false;
                };
                if !(next.is_ascii_punctuation() || b"dDwWsSbBnrtfv".contains(&next)) {
                    return false;
                }
                i += 2;
                continue;
            }
            b'(' if b.get(i + 1) == Some(&b'?') && b.get(i + 2) != Some(&b':') => return false,
            b'[' if b.get(i + 1) == Some(&b'[') => return false,
            _ => {}
        }
        i += 1;
    }
    true
}
