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

/// Every DNR resource type a filter can name, with `main_frame`.
const ALL_TYPES: [&str; 12] = [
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
    let mut regexes = 0usize;
    let mut rules: Vec<Value> = Vec::new();
    for line in texts.iter().flat_map(|t| t.lines()) {
        let line = line.trim();
        if disabled.contains(&normalized(line)) {
            continue;
        }
        let Some(rule) = convert(line) else {
            continue;
        };
        if rule.regex {
            if regexes >= MAX_GECKO_REGEX_RULES {
                continue;
            }
            regexes += 1;
        }
        let key = rule.value.to_string();
        if seen.insert(key) {
            rules.push(rule.value);
        }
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
            "resourceTypes": ["main_frame", "sub_frame"],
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
}

/// What a rule's `$` options say, as far as DNR can express it.
#[derive(Default)]
struct Options {
    third_party: Option<bool>,
    initiators: Vec<String>,
    not_initiators: Vec<String>,
    requests: Vec<String>,
    not_requests: Vec<String>,
    types: Vec<&'static str>,
    not_types: Vec<&'static str>,
    important: bool,
    match_case: bool,
    document: bool,
}

/// The rule a `badfilter` line disables, as [`normalized`] text.
fn badfilter_target(line: &str) -> Option<String> {
    let line = line.trim();
    let (pattern, opts) = split_options(line);
    let opts = opts?;
    if !opts.split(',').any(|o| o.trim() == "badfilter") {
        return None;
    }
    let rest: Vec<&str> = opts
        .split(',')
        .map(str::trim)
        .filter(|o| *o != "badfilter")
        .collect();
    let text = if rest.is_empty() {
        pattern.to_owned()
    } else {
        format!("{pattern}${}", rest.join(","))
    };
    Some(normalized(&text))
}

/// A rule's text with its options sorted, so a `badfilter` matches its
/// target whatever the option order.
fn normalized(line: &str) -> String {
    match split_options(line) {
        (pattern, Some(opts)) => {
            let mut o: Vec<String> = opts.split(',').map(canonical_option).collect();
            o.sort_unstable();
            format!("{pattern}${}", o.join(","))
        }
        (pattern, None) => pattern.to_owned(),
    }
}

/// An option under one name, whatever alias or case the list used.
fn canonical_option(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let name = match lower.split_once('=') {
        Some((k, _)) => k,
        None => lower.as_str(),
    };
    let canonical = match name {
        "3p" | "~first-party" | "~1p" => "third-party",
        "1p" | "~third-party" | "~3p" => "first-party",
        "css" => "stylesheet",
        "~css" => "~stylesheet",
        "xhr" => "xmlhttprequest",
        "~xhr" => "~xmlhttprequest",
        "frame" => "subdocument",
        "~frame" => "~subdocument",
        "doc" => "document",
        "beacon" => "ping",
        "from" => "domain",
        _ => return lower,
    };
    match lower.split_once('=') {
        Some((_, v)) => format!("{canonical}={v}"),
        None => canonical.to_owned(),
    }
}

/// Split a rule into its pattern and its options. A regex pattern
/// (`/.../`) keeps any `$` inside it.
fn split_options(rule: &str) -> (&str, Option<&str>) {
    let search_from = if rule.starts_with('/') || rule.starts_with("@@/") {
        rule.rfind('/').unwrap_or(0)
    } else {
        0
    };
    match rule[search_from..].rfind('$') {
        Some(i) => (&rule[..search_from + i], Some(&rule[search_from + i + 1..])),
        None => (rule, None),
    }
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
    let opts = parse_options(opts.unwrap_or(""), exception)?;
    let mut condition = Map::new();
    let mut regex = false;
    if let Some(inner) = pattern
        .strip_prefix('/')
        .and_then(|p| p.strip_suffix('/'))
        .filter(|p| !p.is_empty())
    {
        if !re2_accepts(inner) {
            return None;
        }
        condition.insert("regexFilter".into(), inner.into());
        regex = true;
    } else {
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
            condition.insert("resourceTypes".into(), json!(opts.types));
        } else if !opts.not_types.is_empty() {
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
    Some(Converted { value, regex })
}

fn is_cosmetic(line: &str) -> bool {
    ["##", "#@#", "#?#", "#$#", "#%#", "#@$#", "#@?#", "#@%#"]
        .iter()
        .any(|m| line.contains(m))
}

/// A DNR `urlFilter` for an ABP pattern: `Some(None)` when it matches every
/// URL (no filter), `None` when DNR cannot take it.
fn url_filter(pattern: &str) -> Option<Option<String>> {
    if !pattern.is_ascii() || pattern.contains(char::is_whitespace) {
        return None;
    }
    // DNR refuses `||*`; a leading wildcard means the same there, and
    // leading or trailing wildcards add nothing to a substring match.
    let p = match pattern.strip_prefix("||") {
        Some(rest) if rest.starts_with('*') => rest,
        _ => pattern,
    };
    let p = if p.starts_with('|') {
        p
    } else {
        p.trim_start_matches('*')
    };
    let p = p.trim_end_matches('*');
    if p.is_empty() || p == "|" || p == "||" {
        return Some(None);
    }
    Some(Some(p.to_ascii_lowercase()))
}

/// Whether a regex filter is one Gecko takes: ASCII, and valid in the
/// RE2-style syntax of the `regex` crate (no look-around, no
/// back-references), small enough to compile quickly. Gecko refuses the
/// whole list for one bad regex, so each is checked here.
fn re2_accepts(re: &str) -> bool {
    re.is_ascii()
        && re.len() <= 1024
        && regex::RegexBuilder::new(re)
            .size_limit(1 << 20)
            .build()
            .is_ok()
}

/// Parse the options; `None` drops the rule (an option DNR cannot honour).
fn parse_options(opts: &str, exception: bool) -> Option<Options> {
    let mut o = Options::default();
    let mut cosmetic_only = exception;
    for raw in opts.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (negated, name) = match raw.strip_prefix('~') {
            Some(n) => (true, n),
            None => (false, raw),
        };
        let (key, value) = match name.split_once('=') {
            Some((k, v)) => (k.to_ascii_lowercase(), Some(v)),
            None => (name.to_ascii_lowercase(), None),
        };
        if !matches!(
            key.as_str(),
            "generichide" | "ghide" | "elemhide" | "ehide" | "specifichide" | "shide"
        ) {
            cosmetic_only = false;
        }
        match (key.as_str(), value) {
            ("third-party" | "3p", None) => o.third_party = Some(!negated),
            ("first-party" | "1p", None) => o.third_party = Some(negated),
            ("domain" | "from", Some(v)) => {
                domains(v, &mut o.initiators, &mut o.not_initiators)?;
            }
            ("to", Some(v)) => domains(v, &mut o.requests, &mut o.not_requests)?,
            ("denyallow", Some(v)) => {
                let mut ignored = Vec::new();
                domains(v, &mut o.not_requests, &mut ignored)?;
            }
            ("important", None) => o.important = true,
            ("match-case", None) => o.match_case = true,
            ("document" | "doc", None) if exception && !negated => o.document = true,
            ("all", None) if !negated => o.types.extend(ALL_TYPES),
            ("generichide" | "ghide" | "elemhide" | "ehide" | "specifichide" | "shide", None)
                if exception => {}
            (k, None) => {
                let ty = resource_type(k)?;
                if negated {
                    o.not_types.push(ty);
                } else {
                    o.types.push(ty);
                }
            }
            _ => return None,
        }
    }
    if cosmetic_only && !opts.trim().is_empty() {
        return None;
    }
    o.types.sort_unstable();
    o.types.dedup();
    o.not_types.sort_unstable();
    o.not_types.dedup();
    Some(o)
}

/// Split a `|`-separated domain option into includes and excludes. `None`
/// when a domain DNR cannot take (non-ASCII, or an `example.*` wildcard)
/// would change what the rule means.
fn domains(value: &str, include: &mut Vec<String>, exclude: &mut Vec<String>) -> Option<()> {
    for d in value.split('|').map(str::trim).filter(|d| !d.is_empty()) {
        let (negated, d) = match d.strip_prefix('~') {
            Some(d) => (true, d),
            None => (false, d),
        };
        if !d.is_ascii() || d.ends_with(".*") || d.contains(['*', '/']) {
            // An include we cannot express would widen the rule; an
            // exclude we cannot express would narrow it to fewer sites:
            // drop the whole rule either way.
            return None;
        }
        let d = d.to_ascii_lowercase();
        if negated {
            exclude.push(d);
        } else {
            include.push(d);
        }
    }
    Some(())
}

/// DNR's name for an ABP resource-type option.
fn resource_type(option: &str) -> Option<&'static str> {
    Some(match option {
        "script" => "script",
        "image" => "image",
        "stylesheet" | "css" => "stylesheet",
        "xmlhttprequest" | "xhr" => "xmlhttprequest",
        "subdocument" | "frame" => "sub_frame",
        "font" => "font",
        "media" => "media",
        "object" | "object-subrequest" => "object",
        "websocket" => "websocket",
        "ping" | "beacon" => "ping",
        "other" => "other",
        "document" | "doc" => "main_frame",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> Vec<Value> {
        let payload = compile(vec![FilterList::new(text).unwrap()]).unwrap();
        assert_eq!(payload.format, RuleFormat::GeckoExtension);
        serde_json::from_slice(&payload.bytes).unwrap()
    }

    fn one(text: &str) -> Value {
        let r = rules(text);
        assert_eq!(r.len(), 1, "{text}: {r:?}");
        r.into_iter().next().unwrap()
    }

    #[test]
    fn network_rules_become_dnr_rules_with_the_same_pattern() {
        let r = one("||ads.example^$script,third-party,domain=a.example|~b.a.example");
        assert_eq!(
            r,
            json!({
                "id": 2,
                "priority": 1,
                "action": {"type": "block"},
                "condition": {
                    "urlFilter": "||ads.example^",
                    "isUrlFilterCaseSensitive": false,
                    "domainType": "thirdParty",
                    "initiatorDomains": ["a.example"],
                    "excludedInitiatorDomains": ["b.a.example"],
                    "resourceTypes": ["script"],
                }
            })
        );
    }

    #[test]
    fn exceptions_and_important_rules_get_their_priorities() {
        let r = rules(
            "||a.example^\n@@||a.example/ok\n||a.example/x$important\n@@||site.example^$document",
        );
        let prio: Vec<(u64, &str)> = r
            .iter()
            .map(|v| {
                (
                    v["priority"].as_u64().unwrap(),
                    v["action"]["type"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            prio,
            [
                (BLOCK, "block"),
                (ALLOW, "allow"),
                (IMPORTANT, "block"),
                (ALLOW, "allowAllRequests")
            ]
        );
        assert_eq!(
            r[3]["condition"]["resourceTypes"],
            json!(["main_frame", "sub_frame"])
        );
        let ids: Vec<u64> = r.iter().map(|v| v["id"].as_u64().unwrap()).collect();
        assert_eq!(ids, [2, 3, 4, 5], "id 1 is kept for site exceptions");
    }

    #[test]
    fn rules_dnr_cannot_express_are_left_out() {
        for text in [
            "example.com##.ad",
            "! comment",
            "[Adblock Plus 2.0]",
            "||a.example^$csp=script-src 'none'",
            "||a.example^$removeparam=utm_source",
            "||a.example^$popup",
            "||a.example^$domain=example.*",
            "||a.example^$domain=例え.jp",
            "/(?!x)ads/",
            "/(a)\\1/",
            "*",
            "@@||a.example^$generichide",
            "||ünïcode.example^",
        ] {
            assert!(rules(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn badfilter_disables_its_target_whatever_the_option_order() {
        let r = rules(
            "||a.example^$script,third-party\n||a.example^$third-party,script,badfilter\n||b.example^",
        );
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["condition"]["urlFilter"], "||b.example^");
    }

    #[test]
    fn redirect_rules_block_and_regex_rules_are_capped() {
        let r = one("||t.example^$redirect=noop.js");
        assert_eq!(r["action"]["type"], "block");
        let many: String = (0..MAX_GECKO_REGEX_RULES + 10)
            .map(|n| format!("/ads{n}[0-9]+/\n"))
            .collect();
        assert_eq!(rules(&many).len(), MAX_GECKO_REGEX_RULES);
        let re = one("/banner[0-9]+\\.gif$/$image");
        assert_eq!(re["condition"]["regexFilter"], "banner[0-9]+\\.gif$");
    }

    #[test]
    fn options_map_to_dnr_names() {
        let r = one("||a.example^$xhr,~third-party,match-case,denyallow=b.example|c.example");
        assert_eq!(r["condition"]["resourceTypes"], json!(["xmlhttprequest"]));
        assert_eq!(r["condition"]["domainType"], "firstParty");
        assert_eq!(r["condition"]["isUrlFilterCaseSensitive"], true);
        assert_eq!(
            r["condition"]["excludedRequestDomains"],
            json!(["b.example", "c.example"])
        );
        let not = one("||a.example^$~image,~font");
        assert_eq!(
            not["condition"]["excludedResourceTypes"],
            json!(["font", "image"])
        );
        let wild = one("||*/ads/*");
        assert_eq!(wild["condition"]["urlFilter"], "/ads/");
        let to = one("*$script,to=ads.example|~ok.ads.example,domain=news.example");
        assert!(to["condition"].get("urlFilter").is_none());
        assert_eq!(to["condition"]["requestDomains"], json!(["ads.example"]));
    }

    #[test]
    fn duplicates_are_dropped_and_output_is_deterministic() {
        let text = "||a.example^\n||a.example^\n||b.example^$script,image";
        let a = compile(vec![FilterList::new(text).unwrap()]).unwrap();
        let b = compile(vec![FilterList::new(text).unwrap()]).unwrap();
        assert_eq!(a, b);
        let r: Vec<Value> = serde_json::from_slice(&a.bytes).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(
            r[1]["condition"]["resourceTypes"],
            json!(["image", "script"])
        );
    }

    #[test]
    fn site_exceptions_add_one_top_priority_rule() {
        let payload = compile(vec![FilterList::new("||a.example^").unwrap()]).unwrap();
        let mut ex = SiteExceptions::new();
        assert_eq!(
            append_site_exceptions(&payload.bytes, &ex).unwrap(),
            payload.bytes
        );
        ex.insert("news.example").unwrap();
        let out = append_site_exceptions(&payload.bytes, &ex).unwrap();
        let r: Vec<Value> = serde_json::from_slice(&out).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[1]["id"], SITE_EXCEPTION_ID);
        assert_eq!(r[1]["priority"], USER);
        assert_eq!(r[1]["condition"]["requestDomains"], json!(["news.example"]));
        let empty = append_site_exceptions(b"[]", &ex).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<Value>>(&empty).unwrap().len(),
            1
        );
        assert_eq!(
            append_site_exceptions(b"nope", &ex),
            Err(Error::CompileFailed)
        );
    }

    #[test]
    fn too_many_rules_are_refused() {
        let text: String = (0..MAX_GECKO_RULES)
            .map(|n| format!("||r{n}.example^\n"))
            .collect();
        assert!(matches!(
            compile(vec![FilterList::new(&text).unwrap()]),
            Err(Error::TooManyRules { .. })
        ));
    }
}
