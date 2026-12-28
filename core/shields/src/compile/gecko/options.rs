//! Reading a filter rule's `$` options for the Gecko compiler, and the
//! `badfilter` normalization.

/// Every DNR resource type a filter can name, with `main_frame`.
pub(super) const ALL_TYPES: [&str; 12] = [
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

/// What a rule's `$` options say, as far as DNR can express it.
#[derive(Default)]
pub(super) struct Options {
    pub(super) third_party: Option<bool>,
    pub(super) initiators: Vec<String>,
    pub(super) not_initiators: Vec<String>,
    pub(super) requests: Vec<String>,
    pub(super) not_requests: Vec<String>,
    pub(super) types: Vec<&'static str>,
    pub(super) not_types: Vec<&'static str>,
    pub(super) important: bool,
    pub(super) match_case: bool,
    pub(super) document: bool,
}

/// The rule a `badfilter` line disables, as [`normalized`] text.
pub(super) fn badfilter_target(line: &str) -> Option<String> {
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
pub(super) fn normalized(line: &str) -> String {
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
pub(super) fn canonical_option(raw: &str) -> String {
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
        "domain" | "to" | "denyallow" => name,
        _ => return lower,
    };
    match lower.split_once('=') {
        Some((_, v)) => format!("{canonical}={}", sorted_values(v)),
        None => canonical.to_owned(),
    }
}

/// A `|`-separated option value in sorted order.
pub(super) fn sorted_values(v: &str) -> String {
    let mut parts: Vec<&str> = v.split('|').map(str::trim).collect();
    parts.sort_unstable();
    parts.join("|")
}

/// Split a rule into its pattern and its options. A regex pattern
/// (`/.../`) keeps any `$` inside it.
pub(super) fn split_options(rule: &str) -> (&str, Option<&str>) {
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

/// Parse the options; `None` drops the rule (an option DNR cannot honour).
pub(super) fn parse_options(opts: &str, exception: bool) -> Option<Options> {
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

/// Split a `|`-separated domain option into includes and excludes.
///
/// A domain DNR cannot take (non-ASCII, an `example.*` wildcard, a port)
/// is handled so the rule only ever gets narrower: an include is left
/// out, but `None` (drop the rule) when no include is left, and `None`
/// for an exclude, which would otherwise widen the rule.
pub(super) fn domains(
    value: &str,
    include: &mut Vec<String>,
    exclude: &mut Vec<String>,
) -> Option<()> {
    let mut dropped_include = false;
    let before = include.len();
    for d in value.split('|').map(str::trim) {
        let (negated, d) = match d.strip_prefix('~') {
            Some(d) => (true, d),
            None => (false, d),
        };
        let d = d.to_ascii_lowercase();
        match (canonical_host(&d), negated) {
            (true, true) => exclude.push(d),
            (true, false) => include.push(d),
            (false, true) => return None,
            (false, false) => dropped_include = true,
        }
    }
    if dropped_include && include.len() == before {
        return None;
    }
    Some(())
}

/// A host as Gecko takes it in a domain condition: lowercase ASCII
/// letters, digits, `-`, `_` and `.` with no empty label, or a bracketed
/// IPv6 literal.
pub(super) fn canonical_host(d: &str) -> bool {
    if let Some(v6) = d.strip_prefix('[').and_then(|d| d.strip_suffix(']')) {
        return !v6.is_empty()
            && v6
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
    }
    !d.is_empty()
        && d.split('.').all(|l| !l.is_empty())
        && d.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

/// DNR's name for an ABP resource-type option.
pub(super) fn resource_type(option: &str) -> Option<&'static str> {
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
