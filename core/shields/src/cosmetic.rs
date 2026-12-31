//! Cosmetic filtering for per-request engines: CSS that hides ad slots,
//! empty frames and cookie banners the network rules cannot remove.
//!
//! Declarative engines get the same rules compiled into their content
//! rules (`css-display-none` in the WebKit compiler), so this is only used
//! with [`BlockingStrategy::PerRequest`](crate::BlockingStrategy::PerRequest).
//!
//! Two steps, as in `adblock-rust`:
//!
//! 1. When a page starts, [`Matcher::page_cosmetics`] returns the CSS for
//!    that site's own rules (`example.com##.ad`) and the page's exceptions.
//! 2. As the page adds elements, the shell's content script collects their
//!    class and id names and asks [`Matcher::generic_cosmetics`] for the
//!    generic rules (`##.ad-banner`) that match them.
//!
//! Rules that need more than CSS (`:has-text(Sponsored)`, `:upward(2)`,
//! `:remove()`) come back from step 1 as data for the content script to
//! carry out ([`PageCosmetics::procedural`], ADR 0030).

use std::collections::HashSet;
use std::fmt;

use adblock::cosmetic_filter_cache::ProceduralOrActionFilter;
use adblock::filters::cosmetic::CosmeticFilterAction;

use crate::{MAX_URL_BYTES, Matcher};

/// Most class or id names taken from one page per call. A hostile page can
/// report any number; the rest are ignored.
pub const MAX_COSMETIC_NAMES: usize = 4_096;
/// Longest class or id name considered, in bytes.
pub const MAX_COSMETIC_NAME_BYTES: usize = 256;
/// Most procedural rules returned for one page. Sites have a handful; each
/// one costs the page a search of its elements.
pub const MAX_PROCEDURAL_RULES: usize = 256;
/// Longest procedural rule, as JSON.
const MAX_PROCEDURAL_BYTES: usize = 16 * 1024;

/// The CSS that hides a page's site-specific ad elements, and what to pass
/// back for its generic rules.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PageCosmetics {
    /// A stylesheet to inject at document start, empty when there is
    /// nothing to hide.
    pub hide_css: String,
    /// Rules CSS cannot express, each a JSON object: `selector` is a list
    /// of steps (`{"type":"has-text","arg":"Ad"}`), and `action`, when
    /// present, says what to do instead of hiding.
    pub procedural: Vec<String>,
    /// Generic rules are off for this page (`$generichide`): skip step 2.
    pub generic_hide_off: bool,
    /// Look for ads that cover the page, and ask
    /// [`SharedMatcher::is_ad_overlay`](crate::SharedMatcher::is_ad_overlay)
    /// about them. Off where `$generichide` says that hiding by looks alone
    /// breaks the site.
    pub overlays: bool,
    pub(crate) exceptions: HashSet<String>,
}

// Selectors come from filter lists and name page elements; keep them out
// of logs.
impl fmt::Debug for PageCosmetics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageCosmetics")
            .field("hide_css_bytes", &self.hide_css.len())
            .field("procedural", &self.procedural.len())
            .field("generic_hide_off", &self.generic_hide_off)
            .finish_non_exhaustive()
    }
}

impl Matcher {
    /// Step 1: the site-specific hiding CSS for the page at `page_url`.
    /// Empty for URLs that are not `http(s)`, too long, or unparsable.
    pub fn page_cosmetics(&self, page_url: &str) -> PageCosmetics {
        if page_url.len() > MAX_URL_BYTES
            || !(page_url.starts_with("https://") || page_url.starts_with("http://"))
        {
            return PageCosmetics::default();
        }
        let res = self.engine().url_cosmetic_resources(page_url);
        let mut selectors: Vec<&str> = res.hide_selectors.iter().map(String::as_str).collect();
        // Stable output: the same page always gets the same stylesheet.
        selectors.sort_unstable();
        let mut hide_css = stylesheet(&selectors);
        let mut actions: Vec<&String> = res.procedural_actions.iter().collect();
        actions.sort_unstable();
        let mut procedural = Vec::new();
        for json in actions {
            let Ok(rule) = serde_json::from_str::<ProceduralOrActionFilter>(json) else {
                continue;
            };
            // The content script applies styles as they are: check them here.
            if matches!(&rule.action, Some(CosmeticFilterAction::Style(s)) if !is_safe_style(s)) {
                continue;
            }
            if let Some((selector, style)) = rule.as_css() {
                if is_safe_selector(&selector) {
                    hide_css.push_str(&format!("{selector}{{{style}}}\n"));
                }
            } else if json.len() <= MAX_PROCEDURAL_BYTES && procedural.len() < MAX_PROCEDURAL_RULES
            {
                procedural.push(json.clone());
            }
        }
        PageCosmetics {
            hide_css,
            procedural,
            generic_hide_off: res.generichide,
            overlays: !res.generichide,
            exceptions: res.exceptions,
        }
    }

    /// Step 2: hiding CSS for generic rules that match the class and id
    /// names found on the page. Names are untrusted: at most
    /// [`MAX_COSMETIC_NAMES`] of each are used, and longer ones than
    /// [`MAX_COSMETIC_NAME_BYTES`] are skipped.
    pub fn generic_cosmetics(
        &self,
        page: &PageCosmetics,
        classes: &[String],
        ids: &[String],
    ) -> String {
        if page.generic_hide_off {
            return String::new();
        }
        let ok = |n: &&String| !n.is_empty() && n.len() <= MAX_COSMETIC_NAME_BYTES;
        let classes = classes.iter().filter(ok).take(MAX_COSMETIC_NAMES);
        let ids = ids.iter().filter(ok).take(MAX_COSMETIC_NAMES);
        let mut selectors = self
            .engine()
            .hidden_class_id_selectors(classes, ids, &page.exceptions);
        selectors.sort_unstable();
        selectors.dedup();
        let refs: Vec<&str> = selectors.iter().map(String::as_str).collect();
        stylesheet(&refs)
    }
}

/// One rule per selector, so a selector the engine cannot parse (a
/// procedural one, or a newer syntax) drops only its own rule. Selectors
/// come from signed lists, but anything that could leave its rule is
/// dropped: braces, comment openers, `@` rules, and backslashes, which
/// could escape the others.
fn stylesheet(selectors: &[&str]) -> String {
    const RULE: &str = "{display:none!important}\n";
    let safe = |s: &&&str| is_safe_selector(s);
    let total: usize = selectors
        .iter()
        .filter(safe)
        .map(|s| s.len() + RULE.len())
        .sum();
    let mut css = String::with_capacity(total);
    for s in selectors.iter().filter(safe) {
        css.push_str(s);
        css.push_str(RULE);
    }
    css
}

/// Whether a selector stays inside its own rule.
fn is_safe_selector(s: &str) -> bool {
    !s.starts_with('@') && !s.contains(';') && only_plain_escapes(s) && stays_inside(s)
}

/// Whether the declarations of a `:style()` rule stay inside its braces
/// and load nothing.
fn is_safe_style(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    stays_inside(s)
        && !s.contains('\\')
        && !["url", "image", "src(", "@", "expression"]
            .iter()
            .any(|bad| lower.contains(bad))
}

/// Whether every backslash escapes a mark that Tailwind-like class names
/// use (`.md\:hidden`), so it can hide neither a brace nor the rule's end.
fn only_plain_escapes(s: &str) -> bool {
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'\\'
            && !matches!(
                bytes.next(),
                Some(
                    b':' | b'.'
                        | b'/'
                        | b'['
                        | b']'
                        | b'%'
                        | b'('
                        | b')'
                        | b'#'
                        | b','
                        | b'!'
                        | b'&'
                        | b'='
                        | b'+'
                        | b'@'
                )
            )
        {
            return false;
        }
    }
    true
}

fn stays_inside(s: &str) -> bool {
    let b = s.as_bytes();
    // `/*` and `*/` both need a `/` next to a `*`.
    !b.is_empty()
        && !b.iter().any(|c| matches!(c, b'{' | b'}'))
        && !b.windows(2).any(|w| w == b"/*" || w == b"*/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FilterList;

    fn matcher(rules: &str) -> Matcher {
        Matcher::new(vec![FilterList::new(rules).unwrap()]).unwrap()
    }

    #[test]
    fn site_rules_hide_only_on_their_site() {
        let m = matcher("news.example##.promo\nnews.example###sidebar-ad\n");
        let page = m.page_cosmetics("https://news.example/story");
        assert_eq!(
            page.hide_css,
            "#sidebar-ad{display:none!important}\n.promo{display:none!important}\n"
        );
        assert!(
            m.page_cosmetics("https://other.example/")
                .hide_css
                .is_empty()
        );
    }

    #[test]
    fn generic_rules_apply_to_the_names_on_the_page() {
        let m = matcher("##.ad-banner\n###top-ad\n");
        let page = m.page_cosmetics("https://any.example/");
        let css = m.generic_cosmetics(
            &page,
            &["ad-banner".into(), "content".into()],
            &["top-ad".into()],
        );
        assert_eq!(
            css,
            "#top-ad{display:none!important}\n.ad-banner{display:none!important}\n"
        );
        assert!(
            m.generic_cosmetics(&page, &["content".into()], &[])
                .is_empty()
        );
    }

    #[test]
    fn exceptions_and_generichide_are_respected() {
        let m = matcher("##.ad-banner\nshop.example#@#.ad-banner\n@@||docs.example^$generichide\n");
        let shop = m.page_cosmetics("https://shop.example/");
        assert!(
            m.generic_cosmetics(&shop, &["ad-banner".into()], &[])
                .is_empty()
        );
        let docs = m.page_cosmetics("https://docs.example/");
        assert!(docs.generic_hide_off);
        assert!(
            m.generic_cosmetics(&docs, &["ad-banner".into()], &[])
                .is_empty()
        );
    }

    #[test]
    fn non_web_and_oversized_pages_get_nothing() {
        let m = matcher("##.ad\n");
        assert_eq!(
            m.page_cosmetics("file:///etc/passwd"),
            PageCosmetics::default()
        );
        let long = format!("https://a.example/{}", "x".repeat(MAX_URL_BYTES));
        assert_eq!(m.page_cosmetics(&long), PageCosmetics::default());
    }

    #[test]
    fn hostile_name_lists_are_bounded() {
        let m = matcher("##.ad\n");
        let page = m.page_cosmetics("https://a.example/");
        let mut names: Vec<String> = (0..MAX_COSMETIC_NAMES).map(|i| format!("n{i}")).collect();
        names.push("ad".into());
        // "ad" comes after the limit, so it is not considered.
        assert!(m.generic_cosmetics(&page, &names, &[]).is_empty());
        let long = "a".repeat(MAX_COSMETIC_NAME_BYTES + 1);
        assert!(m.generic_cosmetics(&page, &[long], &[]).is_empty());
    }

    #[test]
    fn regression_one_bad_selector_cannot_void_or_escape_the_others() {
        assert_eq!(
            stylesheet(&[".a", "x{}body", ".b"]),
            ".a{display:none!important}\n.b{display:none!important}\n"
        );
        for bad in ["}", ".a/*", "@import url(x)", ".a\\7d", ".a;b", "*/"] {
            assert!(stylesheet(&[bad]).is_empty(), "{bad}");
        }
    }

    #[test]
    fn class_names_with_escaped_marks_are_hidden() {
        let css = stylesheet(&[r".md\:w-1\/2", r".a\", r".a\}", r".a\\"]);
        assert_eq!(css, ".md\\:w-1\\/2{display:none!important}\n");
    }

    #[test]
    fn style_rules_become_css() {
        let m = matcher("news.example##.wall:style(overflow: auto !important)\n");
        let page = m.page_cosmetics("https://news.example/");
        assert_eq!(page.hide_css, ".wall{overflow: auto !important}\n");
        assert!(page.procedural.is_empty());
        assert!(
            m.page_cosmetics("https://other.example/")
                .hide_css
                .is_empty()
        );
    }

    #[test]
    fn regression_a_style_rule_cannot_leave_its_braces_or_load_anything() {
        for bad in [
            "color: red} body{display:none",
            "background: url(https://t.example/p)",
            "background: URL (https://t.example/p)",
            "background: image-set('https://t.example/p' 1x)",
            "color: red /* x",
            "co\\6cor: red",
        ] {
            assert!(!is_safe_style(bad), "{bad}");
        }
        assert!(is_safe_style("margin-top: 0 !important; color: red"));
    }

    #[test]
    fn regression_a_procedural_style_rule_cannot_load_anything() {
        let m = matcher(
            "news.example##.a:has-text(x):style(background: image(https://t.example/p))\n\
             news.example##.b:has-text(x):style(margin: 0)\n",
        );
        let page = m.page_cosmetics("https://news.example/");
        assert_eq!(page.procedural.len(), 1, "{:?}", page.procedural);
        assert!(page.procedural[0].contains("margin"));
    }

    #[test]
    fn rules_css_cannot_express_are_returned_as_steps() {
        let m = matcher(
            "news.example##.card:has-text(Sponsored)\n\
             news.example##.label:upward(2)\n\
             news.example##.overlay:remove()\n\
             news.example##.plain\n",
        );
        let page = m.page_cosmetics("https://news.example/");
        assert_eq!(page.hide_css, ".plain{display:none!important}\n");
        assert_eq!(
            page.procedural,
            [
                r#"{"selector":[{"type":"css-selector","arg":".card"},{"type":"has-text","arg":"Sponsored"}]}"#,
                r#"{"selector":[{"type":"css-selector","arg":".label"},{"type":"upward","arg":"2"}]}"#,
                r#"{"selector":[{"type":"css-selector","arg":".overlay"}],"action":{"type":"remove"}}"#,
            ]
        );
        assert!(
            m.page_cosmetics("https://other.example/")
                .procedural
                .is_empty()
        );
    }

    #[test]
    fn procedural_exceptions_and_limits_are_respected() {
        let m = matcher("news.example##.card:has-text(Ad)\nnews.example#@#.card:has-text(Ad)\n");
        let page = m.page_cosmetics("https://news.example/");
        assert!(page.procedural.is_empty());
        let many: String = (0..MAX_PROCEDURAL_RULES + 5)
            .map(|i| format!("news.example##.c{i}:has-text(Ad)\n"))
            .collect();
        let page = matcher(&many).page_cosmetics("https://news.example/");
        assert_eq!(page.procedural.len(), MAX_PROCEDURAL_RULES);
    }

    #[test]
    fn debug_output_hides_selectors() {
        let m = matcher("news.example##.secret-slot\n");
        let page = m.page_cosmetics("https://news.example/");
        assert!(!format!("{page:?}").contains("secret"));
    }
}
