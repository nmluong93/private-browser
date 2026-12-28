//! Scriptlets: small scripts that filter rules ask to run in a page
//! (`example.com##+js(set-constant, adsEnabled, false)`), to defuse
//! anti-adblock walls and trackers that network blocking cannot reach
//! (ADR 0012).
//!
//! The scripts themselves are *resources* that come only in a signed
//! bundle ([`ListCategory::Resources`](crate::ListCategory)); the browser
//! ships none and never fetches one from anywhere else. Rules can only pick
//! a resource by name and pass it arguments.
//!
//! Only function-style resources (`function name(...) { ... }`) are kept:
//! their arguments are passed as JSON strings. Old template-style resources
//! paste arguments into the script text with incomplete escaping, so a
//! rule could write its own code; they are dropped.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::resources::{MimeType, Resource, ResourceType};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::{Error, FilterList, MAX_LIST_BYTES, MAX_URL_BYTES};

/// Most resources in one bundle (uBlock Origin has about 300 scriptlets).
pub const MAX_RESOURCES: usize = 1024;
/// Largest resource, as base64 text.
pub const MAX_RESOURCE_BYTES: usize = 256 * 1024;
/// Largest script returned for one page. A larger one is not injected at
/// all: half a script could break the page.
pub const MAX_PAGE_SCRIPT_BYTES: usize = 1024 * 1024;
const MAX_NAME_BYTES: usize = 128;
const MAX_ALIASES: usize = 8;
const MAX_DEPENDENCIES: usize = 16;
/// Most scriptlet rules kept from all lists, and the longest rule line.
/// With function-style resources a page's script is the resources it uses
/// (each once) plus one call per matching rule, and function names are at
/// most 128 bytes, so these two bound it to a few tens of MB in the worst
/// case, before the page limit drops it.
pub const MAX_SCRIPTLET_RULES: usize = 20_000;
const MAX_SCRIPTLET_RULE_BYTES: usize = 1024;

/// Scriptlet resources from a signed bundle, checked.
#[derive(Clone, Default)]
pub struct Resources(Vec<Resource>);

impl Resources {
    /// Parse a resources list: a JSON array in `adblock-rust`'s resource
    /// format. The text is untrusted even though it was signed: sizes and
    /// counts are bounded and names are plain file names. Kept: scriptlets
    /// whose content is a named function, and the `fn/javascript` helpers
    /// they depend on. Dropped: template-style scripts (unsafe argument
    /// handling), `trusted-*` scriptlets and anything that needs a
    /// permission or depends on such a resource, and redirect resources
    /// such as images (see [`Redirects`](crate::Redirects)).
    pub fn parse(json: &str) -> Result<Self, Error> {
        let mut kept = parse_checked(json)?;
        kept.retain(is_safe_script);
        // Drop scriptlets whose helpers were dropped, until none is left
        // (a dependency can depend on another). Dependencies must use the
        // canonical name: `adblock-rust` detects a cycle by canonical name
        // only, so a dependency on an alias could recurse without end.
        loop {
            let names: std::collections::HashSet<&str> =
                kept.iter().map(|r| r.name.as_str()).collect();
            let keep: Vec<bool> = kept
                .iter()
                .map(|r| r.dependencies.iter().all(|d| names.contains(d.as_str())))
                .collect();
            if keep.iter().all(|k| *k) {
                break;
            }
            let mut flags = keep.into_iter();
            kept.retain(|_| flags.next().unwrap_or(false));
        }
        Ok(Self(kept))
    }

    /// Add `other`'s resources, keeping the total within
    /// [`MAX_RESOURCES`].
    pub fn append(&mut self, other: Resources) -> Result<(), Error> {
        if self.0.len() + other.0.len() > MAX_RESOURCES {
            return Err(Error::ResourcesMalformed);
        }
        self.0.extend(other.0);
        Ok(())
    }

    /// Number of script resources kept.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Resources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Resources({})", self.0.len())
    }
}

/// Parse a resources list and check what every resource must meet: the
/// list's size, the number of resources, plain file names and the size of
/// each one. Any violation rejects the whole list.
pub(crate) fn parse_checked(json: &str) -> Result<Vec<Resource>, Error> {
    if json.len() > MAX_LIST_BYTES {
        return Err(Error::ListTooLarge {
            bytes: json.len(),
            limit: MAX_LIST_BYTES,
        });
    }
    let all: Vec<Resource> = serde_json::from_str(json).map_err(|_| Error::ResourcesMalformed)?;
    if all.len() > MAX_RESOURCES {
        return Err(Error::ResourcesMalformed);
    }
    for r in &all {
        let names_ok = valid_name(&r.name)
            && r.aliases.len() <= MAX_ALIASES
            && r.aliases.iter().all(|a| valid_name(a))
            && r.dependencies.len() <= MAX_DEPENDENCIES
            && r.dependencies.iter().all(|d| valid_name(d));
        if !names_ok || r.content.len() > MAX_RESOURCE_BYTES {
            return Err(Error::ResourcesMalformed);
        }
    }
    Ok(all)
}

/// Resources named or aliased `trusted-*`, or needing a permission, are
/// never used: lists get no permissions.
pub(crate) fn is_privileged(r: &Resource) -> bool {
    let trusted = |n: &String| n.starts_with("trusted-");
    r.permission.to_bits() != 0 || trusted(&r.name) || r.aliases.iter().any(trusted)
}

fn is_safe_script(r: &Resource) -> bool {
    if is_privileged(r) {
        return false;
    }
    let Ok(content) = BASE64.decode(&r.content) else {
        return false;
    };
    let Ok(content) = std::str::from_utf8(&content) else {
        return false;
    };
    match r.kind {
        // Helpers: only ever included as dependencies, never called with
        // arguments.
        ResourceType::Mime(MimeType::FnJavascript) => true,
        ResourceType::Template | ResourceType::Mime(MimeType::ApplicationJavascript) => {
            is_named_function(content)
        }
        _ => false,
    }
}

/// Whether `js` starts the way `adblock-rust` recognises a function-style
/// scriptlet (`function name(`), which it calls with JSON-quoted
/// arguments. Anything else would be filled in as a template.
fn is_named_function(js: &str) -> bool {
    let Some(rest) = js.strip_prefix("function") else {
        return false;
    };
    let after_space = rest.trim_start();
    if after_space.len() == rest.len() {
        return false;
    }
    let name_len = after_space
        .find(|c: char| c == '(' || c == ')' || c == '{' || c == '}' || c.is_whitespace())
        .unwrap_or(after_space.len());
    // The name is repeated in every call: bound it like resource names.
    name_len > 0
        && name_len <= MAX_NAME_BYTES
        && after_space[name_len..].trim_start().starts_with('(')
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// The scriptlet rules of a rule set, with the resources they use. Holds
/// only `+js(...)` rules, not the whole lists, so it stays small next to
/// the matcher (or the engine's compiled rules on WebKit).
pub struct PageScripts {
    engine: Engine,
    rules: usize,
}

impl PageScripts {
    /// Build from the same lists the blocking rules come from. Only lines
    /// that are scriptlet rules or scriptlet exceptions are parsed.
    ///
    /// Lists get no extra permissions, so resources that need one (such
    /// as uBlock Origin's `trusted-*` scriptlets, which can set cookies)
    /// are never injected.
    pub fn new(lists: &[FilterList], resources: Resources) -> Self {
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::CosmeticOnly,
            ..ParseOptions::default()
        };
        let mut rules = 0;
        for list in lists {
            let mut text = String::new();
            for line in list.text().lines().filter(|l| is_scriptlet_rule(l)) {
                if rules == MAX_SCRIPTLET_RULES {
                    break;
                }
                text.push_str(line);
                text.push('\n');
                rules += 1;
            }
            set.add_filter_list(text, opts);
        }
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources.0);
        Self { engine, rules }
    }

    /// Number of scriptlet lines given to the parser (rules and
    /// exceptions; a few may still be refused by it, such as generic
    /// `##+js` rules, which `adblock-rust` does not support).
    pub fn rule_count(&self) -> usize {
        self.rules
    }

    /// The script to run in the document (page or frame) at `frame_url`
    /// before its own scripts, or an empty string. Rules match the
    /// document's own URL, as in other blockers. Empty for URLs that are
    /// not `http(s)` or too long, and when the script would be over
    /// [`MAX_PAGE_SCRIPT_BYTES`].
    pub fn script_for(&self, frame_url: &str) -> String {
        if self.rules == 0
            || frame_url.len() > MAX_URL_BYTES
            || !(frame_url.starts_with("https://") || frame_url.starts_with("http://"))
        {
            return String::new();
        }
        let script = self
            .engine
            .url_cosmetic_resources(frame_url)
            .injected_script;
        if script.len() > MAX_PAGE_SCRIPT_BYTES {
            return String::new();
        }
        script
    }
}

impl std::fmt::Debug for PageScripts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PageScripts(rules: {})", self.rules)
    }
}

/// `##+js(` rules and their `#@#+js(` exceptions, within the line limit.
fn is_scriptlet_rule(line: &str) -> bool {
    line.len() <= MAX_SCRIPTLET_RULE_BYTES && (line.contains("##+js(") || line.contains("#@#+js("))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET_CONSTANT: &str = "function setConstant(name, value) { window[name] = value; }";

    /// A resource as a list publisher would ship it.
    fn resource(name: &str, kind: &str, js: &str) -> String {
        let content = BASE64.encode(js);
        format!(r#"{{"name":"{name}","aliases":[],"kind":{kind},"content":"{content}"}}"#)
    }

    fn set_constant() -> String {
        resource("set-constant.js", r#""template""#, SET_CONSTANT)
    }

    fn resources() -> Resources {
        let json = format!(
            "[{},{}]",
            set_constant(),
            resource("noop.png", r#"{"mime":"image/png"}"#, "png")
        );
        Resources::parse(&json).unwrap()
    }

    fn scripts(rules: &str) -> PageScripts {
        PageScripts::new(&[FilterList::new(rules).unwrap()], resources())
    }

    #[test]
    fn a_site_rule_calls_its_scriptlet_with_quoted_arguments() {
        let s = scripts("news.example##+js(set-constant, adsOn, no)\n||ads.example^");
        let script = s.script_for("https://news.example/story");
        assert!(script.contains(SET_CONSTANT), "{script}");
        assert!(script.contains(r#"setConstant("adsOn", "no")"#), "{script}");
        assert!(s.script_for("https://other.example/").is_empty());
        assert_eq!(s.rule_count(), 1);
    }

    #[test]
    fn regression_a_rule_cannot_break_out_of_its_arguments() {
        let s = scripts(
            "news.example##+js(set-constant, a'];alert(1);//, \"b\\\\\")\n\
             news.example##+js(set-constant, x`${alert(2)}`, y)",
        );
        let script = s.script_for("https://news.example/");
        // Every argument arrives as one JSON string literal.
        assert!(
            script.contains(r#"setConstant("a'];alert(1);//", "#),
            "{script}"
        );
        assert!(
            script.contains(r#"setConstant("x`${alert(2)}`", "y")"#),
            "{script}"
        );
        assert!(!script.contains("alert(1);//,"), "{script}");
    }

    #[test]
    fn template_style_resources_are_dropped() {
        let json = format!(
            "[{}]",
            resource(
                "set-constant.js",
                r#""template""#,
                "window['{{1}}'] = '{{2}}';"
            )
        );
        assert!(Resources::parse(&json).unwrap().is_empty());
        for js in [
            "functionx(a) {}",
            "function (a) {}",
            "var f = function g(a) {}",
            "",
        ] {
            let json = format!("[{}]", resource("f.js", r#""template""#, js));
            assert!(Resources::parse(&json).unwrap().is_empty(), "{js}");
        }
        let json = format!(
            "[{}]",
            resource("bad.js", r#""template""#, "x").replace("eA==", "!!")
        );
        assert!(Resources::parse(&json).unwrap().is_empty());
    }

    #[test]
    fn exceptions_and_unknown_resources_inject_nothing() {
        let s = scripts(
            "news.example##+js(set-constant, a, b)\n\
             news.example#@#+js(set-constant, a, b)\n\
             shop.example##+js(missing-scriptlet)",
        );
        assert!(s.script_for("https://news.example/").is_empty());
        assert!(s.script_for("https://shop.example/").is_empty());
    }

    #[test]
    fn non_web_and_oversized_urls_get_no_script() {
        let s = scripts("any.example##+js(set-constant, a, b)");
        assert!(!s.script_for("https://any.example/").is_empty());
        assert!(s.script_for("file:///any.example/").is_empty());
        let long = format!("https://any.example/{}", "a".repeat(MAX_URL_BYTES));
        assert!(s.script_for(&long).is_empty());
    }

    #[test]
    fn only_script_resources_are_kept() {
        assert_eq!(resources().len(), 1);
    }

    #[test]
    fn regression_trusted_scriptlets_never_run_even_without_a_permission() {
        let cookie = "function trustedSetCookie(v) { document.cookie = v; }";
        let helper = r#"{"name":"cookie-helper.fn","kind":{"mime":"fn/javascript"},"content":"ZnVuY3Rpb24gaCgpIHt9"}"#;
        let json = format!(
            "[{},{},{},{}]",
            resource("trusted-set-cookie.js", r#""template""#, cookie),
            resource("set-cookie-alias.js", r#""template""#, cookie)
                .replace(r#""aliases":[]"#, r#""aliases":["trusted-alias.js"]"#),
            resource("uses-trusted.js", r#""template""#, "function u() {}").replace(
                r#""aliases":[]"#,
                r#""aliases":[],"dependencies":["trusted-set-cookie.js"]"#
            ),
            set_constant()
        );
        let parsed = Resources::parse(&format!("{},{}]", &json[..json.len() - 1], helper)).unwrap();
        // Only set-constant and the harmless helper are left.
        assert_eq!(parsed.len(), 2);
        let s = PageScripts::new(
            &[FilterList::new(
                "bank.example##+js(trusted-set-cookie, x=1)\n\
                 bank.example##+js(set-cookie-alias, x=1)\n\
                 bank.example##+js(uses-trusted)\n\
                 bank.example##+js(set-constant, a, b)",
            )
            .unwrap()],
            parsed,
        );
        let script = s.script_for("https://bank.example/");
        assert!(script.contains(r#"setConstant("a", "b")"#), "{script}");
        assert!(!script.contains("document.cookie"), "{script}");
    }

    #[test]
    fn regression_a_dependency_on_an_alias_cannot_recurse_forever() {
        let helper = r#"{"name":"a.fn","aliases":["b.fn"],"kind":{"mime":"fn/javascript"},"content":"ZnVuY3Rpb24gaCgpIHt9","dependencies":["b.fn"]}"#;
        let user = resource("uses.js", r#""template""#, "function u() {}")
            .replace(r#""aliases":[]"#, r#""aliases":[],"dependencies":["a.fn"]"#);
        let parsed = Resources::parse(&format!("[{helper},{user},{}]", set_constant())).unwrap();
        // The helper and the scriptlet that needs it are gone.
        assert_eq!(parsed.len(), 1);
        let s = PageScripts::new(
            &[
                FilterList::new("x.example##+js(uses)\nx.example##+js(set-constant, a, b)")
                    .unwrap(),
            ],
            parsed,
        );
        let script = s.script_for("https://x.example/");
        assert!(script.contains("setConstant"), "{script}");
        assert!(!script.contains("function u"), "{script}");
    }

    #[test]
    fn a_function_name_longer_than_a_resource_name_is_refused() {
        let long = format!("function {}(a) {{}}", "f".repeat(MAX_NAME_BYTES + 1));
        let json = format!("[{}]", resource("long.js", r#""template""#, &long));
        assert!(Resources::parse(&json).unwrap().is_empty());
    }

    #[test]
    fn resources_that_need_a_permission_are_dropped() {
        let json = format!(
            "[{}]",
            set_constant().replace(r#""content""#, r#""permission":1,"content""#)
        );
        assert!(Resources::parse(&json).unwrap().is_empty());
    }

    #[test]
    fn hostile_resource_lists_are_refused() {
        let ok = set_constant();
        for bad in [
            "not json".to_owned(),
            "{}".to_owned(),
            format!("[{}]", ok.replace("set-constant.js", "../evil.js")),
            format!("[{}]", ok.replace("set-constant.js", "")),
            format!(
                "[{}]",
                ok.replace("set-constant.js", &"x".repeat(MAX_NAME_BYTES + 1))
            ),
            format!(
                "[{}]",
                resource("big.js", r#""template""#, &"x".repeat(MAX_RESOURCE_BYTES))
            ),
            format!("[{}]", vec![ok.as_str(); MAX_RESOURCES + 1].join(",")),
        ] {
            assert_eq!(
                Resources::parse(&bad).err(),
                Some(Error::ResourcesMalformed),
                "{}",
                &bad[..bad.len().min(60)]
            );
        }
    }

    #[test]
    fn scriptlet_rules_are_bounded_in_count_and_length() {
        let mut rules: String = (0..MAX_SCRIPTLET_RULES + 10)
            .map(|i| format!("s{i}.example##+js(set-constant, a, b)\n"))
            .collect();
        rules.push_str(&format!(
            "long.example##+js(set-constant, {}, b)\n",
            "a".repeat(MAX_SCRIPTLET_RULE_BYTES)
        ));
        let s = scripts(&rules);
        assert_eq!(s.rule_count(), MAX_SCRIPTLET_RULES);
        assert!(s.script_for("https://long.example/").is_empty());
    }

    #[test]
    fn a_page_script_over_the_limit_is_dropped_whole() {
        // One large resource used once, plus many calls on one site.
        let body = "x".repeat(MAX_RESOURCE_BYTES / 2);
        let big = format!("function big(a) {{ /*{body}*/ }}");
        let json = format!("[{}]", resource("big.js", r#""template""#, &big));
        let arg = "y".repeat(900);
        let rules: String = (0..1_200)
            .map(|i| format!("site.example##+js(big, {i}{arg})\n"))
            .chain(std::iter::once("small.example##+js(big, 1)\n".to_owned()))
            .collect();
        let s = PageScripts::new(
            &[FilterList::new(rules).unwrap()],
            Resources::parse(&json).unwrap(),
        );
        assert!(!s.script_for("https://small.example/").is_empty());
        assert!(s.script_for("https://site.example/").is_empty());
    }

    #[test]
    fn debug_output_shows_counts_only() {
        assert_eq!(format!("{:?}", resources()), "Resources(1)");
        assert_eq!(
            format!("{:?}", scripts("a.example##+js(set-constant, x, y)")),
            "PageScripts(rules: 1)"
        );
    }
}
