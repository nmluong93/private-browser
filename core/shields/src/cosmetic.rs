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
//! Scriptlets and procedural filters are not applied yet (ADR 0008).

use std::collections::HashSet;
use std::fmt;

use crate::{MAX_URL_BYTES, Matcher};

/// Most class or id names taken from one page per call. A hostile page can
/// report any number; the rest are ignored.
pub const MAX_COSMETIC_NAMES: usize = 4_096;
/// Longest class or id name considered, in bytes.
pub const MAX_COSMETIC_NAME_BYTES: usize = 256;

/// The CSS that hides a page's site-specific ad elements, and what to pass
/// back for its generic rules.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PageCosmetics {
    /// A stylesheet to inject at document start, empty when there is
    /// nothing to hide.
    pub hide_css: String,
    /// Generic rules are off for this page (`$generichide`): skip step 2.
    pub generic_hide_off: bool,
    pub(crate) exceptions: HashSet<String>,
}

// Selectors come from filter lists and name page elements; keep them out
// of logs.
impl fmt::Debug for PageCosmetics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageCosmetics")
            .field("hide_css_bytes", &self.hide_css.len())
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
        PageCosmetics {
            hide_css: stylesheet(&selectors),
            generic_hide_off: res.generichide,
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
    // One pass over the bytes: `/*` and `*/` both need a `/` and a `*`,
    // so rejecting `*` next to `/` is enough.
    let safe = |s: &&&str| {
        let b = s.as_bytes();
        !b.is_empty()
            && b[0] != b'@'
            && !b.iter().any(|c| matches!(c, b'{' | b'}' | b'\\' | b';'))
            && !b.windows(2).any(|w| w == b"/*" || w == b"*/")
    };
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
    fn debug_output_hides_selectors() {
        let m = matcher("news.example##.secret-slot\n");
        let page = m.page_cosmetics("https://news.example/");
        assert!(!format!("{page:?}").contains("secret"));
    }
}
