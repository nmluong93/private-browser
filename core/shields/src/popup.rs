//! Pop-ups: whether a page may open a new tab at an address.
//!
//! Lists name ad pop-ups with a `popup` option (`||ads.example^$popup`),
//! which `adblock-rust` does not know and skips. Rules for whole pages
//! (`$document`, `$all`) mean pop-ups too: they name addresses nobody wants
//! to land on. Both kinds go into a small engine of their own, so they never
//! affect the requests inside a page.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;

use crate::FilterList;
use crate::compile::{is_cosmetic, split_options};

/// The rules that decide about new tabs.
pub(crate) struct PopupRules {
    engine: Engine,
}

impl PopupRules {
    pub(crate) fn new(lists: &[FilterList]) -> Self {
        let mut set = FilterSet::new(false);
        let opts = ParseOptions {
            rule_types: RuleTypes::NetworkOnly,
            ..ParseOptions::default()
        };
        for list in lists {
            let mut text = String::new();
            for rule in list.text().lines().filter_map(as_page_rule) {
                text.push_str(&rule);
                text.push('\n');
            }
            set.add_filter_list(text, opts);
        }
        Self {
            engine: Engine::new_with_filter_set(set),
        }
    }

    /// Whether the page at `source` may not open `url` in a new tab.
    pub(crate) fn blocks(&self, url: &str, source: &str) -> bool {
        Request::new(url, source, "document", "GET")
            .is_ok_and(|r| self.engine.check_network_request(&r).should_block())
    }
}

/// A rule about pop-ups or whole pages, written as a rule for pages, which
/// `adblock-rust` reads. `None` for every other line.
fn as_page_rule(line: &str) -> Option<String> {
    let line = line.trim();
    // Most lines: no need to look closer.
    if !["popup", "doc", "all"].iter().any(|o| line.contains(o))
        || line.starts_with('!')
        || is_cosmetic(line)
    {
        return None;
    }
    let (pattern, options) = split_options(line);
    let mut about_pages = false;
    let options: Vec<&str> = options?
        .split(',')
        .map(|option| match option.trim() {
            "popup" | "document" | "doc" | "all" => {
                about_pages = true;
                "document"
            }
            other => other,
        })
        .collect();
    about_pages.then(|| format!("{pattern}${}", options.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decision, Matcher, RequestInfo, ResourceType};

    const PAGE: &str = "https://video.example/watch";

    fn rules(text: &str) -> PopupRules {
        PopupRules::new(&[FilterList::new(text).unwrap()])
    }

    #[test]
    fn popup_rules_block_new_tabs() {
        let r = rules("||ads.example^$popup,third-party");
        assert!(r.blocks("https://ads.example/win", PAGE));
        assert!(r.blocks("https://go.ads.example/win?x=1", PAGE));
        assert!(!r.blocks("https://shop.example/", PAGE));
        assert!(
            !r.blocks("https://ads.example/a", "https://ads.example/"),
            "the site's own tabs are not third-party"
        );
    }

    #[test]
    fn rules_for_whole_pages_block_new_tabs_too() {
        for rule in [
            "||scam.example^$document",
            "||scam.example^$doc",
            "||scam.example^$all",
            "||scam.example^$script,popup",
        ] {
            assert!(rules(rule).blocks("https://scam.example/", PAGE), "{rule}");
        }
    }

    #[test]
    fn rules_about_requests_inside_a_page_never_block_a_new_tab() {
        // A link to an ad company's own site must still open.
        for rule in [
            "||ads.example^",
            "||ads.example^$third-party",
            "||ads.example^$script",
            "/popup/*$script",
            "||ads.example^$~popup",
            "ads.example##.popup",
            "! ||ads.example^$popup",
        ] {
            assert!(
                !rules(rule).blocks("https://ads.example/popup/", PAGE),
                "{rule}"
            );
        }
    }

    #[test]
    fn popup_exceptions_and_site_lists_are_respected() {
        let r = rules(
            "||ads.example^$popup\n@@||ads.example/login$popup\n\
             $popup,third-party,domain=video.example\n@@||help.example^$popup",
        );
        assert!(!r.blocks("https://ads.example/login", PAGE));
        assert!(r.blocks("https://ads.example/", "https://other.example/"));
        assert!(r.blocks("https://anything.example/", PAGE));
        assert!(!r.blocks("https://help.example/", PAGE));
        assert!(!r.blocks("https://anything.example/", "https://other.example/"));
    }

    #[test]
    fn badfilter_turns_a_popup_rule_off() {
        let r = rules("||ads.example^$popup\n||ads.example^$popup,badfilter");
        assert!(!r.blocks("https://ads.example/", PAGE));
    }

    #[test]
    fn a_popup_rule_blocks_no_request_inside_a_page() {
        let m = Matcher::new(vec![FilterList::new("||ads.example^$popup").unwrap()]).unwrap();
        let ask = |kind| m.decide(&RequestInfo::new("https://ads.example/a.js", PAGE, kind));
        assert_eq!(ask(ResourceType::Popup), Decision::Block);
        assert_eq!(ask(ResourceType::Script), Decision::Allow);
        assert_eq!(ask(ResourceType::Document), Decision::Allow);
    }
}
