//! Property tests: shields must never panic on hostile input, and the
//! per-request matcher, the WebKit rules and the Gecko rules must agree on
//! what they block.

#![allow(clippy::unwrap_used)]

use pb_ports::fakes::{SimulatedGeckoTarget, SimulatedWebKitTarget};
use pb_ports::{RuleFormat, ShieldsTarget};
use pb_shields::{
    BlockingStrategy, Compiled, DangerousSites, FilterList, Matcher, Overlay, RequestInfo,
    ResourceType, Tap, compile,
};
use proptest::prelude::*;

const TYPES: [ResourceType; 5] = [
    ResourceType::Script,
    ResourceType::Image,
    ResourceType::Stylesheet,
    ResourceType::Xhr,
    ResourceType::Font,
];

fn webkit_name(t: ResourceType) -> &'static str {
    match t {
        ResourceType::Script => "script",
        ResourceType::Image => "image",
        ResourceType::Stylesheet => "style-sheet",
        ResourceType::Font => "font",
        _ => "raw",
    }
}

fn gecko_name(t: ResourceType) -> &'static str {
    match t {
        ResourceType::Script => "script",
        ResourceType::Image => "image",
        ResourceType::Stylesheet => "stylesheet",
        ResourceType::Font => "font",
        ResourceType::Xhr => "xmlhttprequest",
        ResourceType::Document => "main_frame",
        ResourceType::Subdocument => "sub_frame",
        _ => "other",
    }
}

fn resource_type() -> impl Strategy<Value = ResourceType> {
    prop::sample::select(TYPES.to_vec())
}

/// Lines that look like filter rules, plus arbitrary noise.
fn list_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        "[|@a-z0-9./*^$=,~#-]{0,40}",
        "##[.#a-z0-9_ -]{1,20}",
        "\\PC{0,40}",
    ];
    prop::collection::vec(line, 0..30).prop_map(|l| l.join("\n"))
}

/// URLs that reach the matcher (network schemes) with hostile parts:
/// unicode and IDN hosts, `%` escapes, ports, empty and huge segments.
fn hostile_url() -> impl Strategy<Value = String> {
    let scheme = prop::sample::select(vec!["https://", "http://", "wss://", "HTTPS://", ""]);
    let host = prop_oneof![
        "[a-z0-9.-]{0,30}",
        "\\PC{0,20}",
        "xn--[a-z0-9-]{1,20}\\.example",
        "[a-z]{1,10}\\.example:[0-9]{1,6}",
        "\\[[0-9a-f:]{0,20}\\]",
    ];
    let rest = prop_oneof![
        "/\\PC{0,60}",
        "/[%0-9A-F]{0,30}",
        "\\?[a-z=&%]{0,40}",
        "#\\PC{0,10}",
        ""
    ];
    (scheme, host, rest).prop_map(|(s, h, r)| format!("{s}{h}{r}"))
}

const HOSTS: [&str; 4] = ["a.example", "b.example", "c.example", "d.example"];

/// Rules from the syntax subset both blocking paths must support.
fn rule() -> impl Strategy<Value = String> {
    let host = prop::sample::select(HOSTS.to_vec());
    let option = prop::sample::select(vec![
        "",
        "$third-party",
        "$script",
        "$image",
        "$script,third-party",
        "$~third-party",
        "$important",
        "$image,important",
        // Redirect rules block like plain ones (ADR 0014).
        "$redirect=noop.js",
        "$script,redirect=noop.js",
        "$redirect=noop.js,important",
        "$script,rewrite=abp-resource:blank-js",
        "$redirect-rule=noop.js",
        "$redirect=noop.js,badfilter",
        "$redirect-rule=noop.js,important",
        "$redirect=other.js",
        "$redirect=other.js,badfilter",
        "$badfilter",
        // Aliases: the same rule written differently.
        "$3p,redirect=noop.js",
        "$third-party,badfilter",
        "$3p,badfilter",
    ]);
    let exception = prop::sample::select(vec![
        "/ok",
        "^$redirect=noop.js",
        "^$redirect-rule=noop.js",
        "/ok$rewrite=abp-resource:blank-js",
    ]);
    prop_oneof![
        3 => (host.clone(), option).prop_map(|(h, o)| format!("||{h}^{o}")),
        1 => (host, exception).prop_map(|(h, e)| format!("@@||{h}{e}")),
        1 => Just("/adserver/*".to_owned()),
    ]
}

/// Rules for Gecko's parity test: [`rule`] plus the forms its DNR
/// mapping must get right (negated types, `domain=`, regexes, case).
fn gecko_rule() -> impl Strategy<Value = String> {
    let host = prop::sample::select(HOSTS.to_vec());
    let option = prop::sample::select(vec![
        "$~image",
        "$~script,~font",
        "$~third-party,~image",
        "$domain=a.example|~www.a.example",
        "$domain=b.example|c.*",
        "$domain=~c.example",
        "$all,~script",
        "$subdocument",
        "$document",
        "$match-case",
    ]);
    let exception = prop::sample::select(vec![
        "^$~image",
        "^$domain=a.example",
        "^$domain=b.example|google.*",
        // `$document` exceptions are left out: the per-request matcher
        // checks each request on its own, not the page it is on.
        "^$subdocument",
    ]);
    prop_oneof![
        4 => rule(),
        3 => (host.clone(), option).prop_map(|(h, o)| format!("||{h}^{o}")),
        2 => (host, exception).prop_map(|(h, e)| format!("@@||{h}{e}")),
        1 => prop::sample::select(vec![
            "/AdServer/",
            "/adserver/(?:y|z)\\.js/",
            "/AdServer/$match-case",
            "/adserver/[a-z]\\.js/$script",
            "*||*adserver",
        ]).prop_map(str::to_owned),
    ]
}

/// A request between the simulated hosts.
fn request() -> impl Strategy<Value = (String, String, ResourceType)> {
    request_of(resource_type())
}

/// [`request`] that may also be a frame load, for Gecko. Page loads are
/// left out on purpose: `adblock` blocks a page for any matching rule,
/// while DNR (like WebKit) needs `$document`, so they differ by design
/// there. The compiler's unit tests check that no Gecko rule blocks a
/// page by accident.
fn gecko_request() -> impl Strategy<Value = (String, String, ResourceType)> {
    let mut types = TYPES.to_vec();
    types.push(ResourceType::Subdocument);
    request_of(prop::sample::select(types))
}

fn request_of(
    types: impl Strategy<Value = ResourceType>,
) -> impl Strategy<Value = (String, String, ResourceType)> {
    let host = prop::sample::select(HOSTS.to_vec());
    let sub = prop::sample::select(vec!["", "www.", "cdn."]);
    let path = prop::sample::select(vec![
        "x.js",
        "ok",
        "adserver/y.js",
        "img/p.png",
        "AdServer/z.js",
    ]);
    (sub, host.clone(), path, host, types).prop_map(|(s, h, p, page, t)| {
        (format!("https://{s}{h}/{p}"), format!("https://{page}/"), t)
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn taps_and_overlays_never_panic_on_hostile_urls(
        url in hostile_url(),
        link in hostile_url(),
        page in "\\PC{0,100}",
        closes in any::<bool>(),
    ) {
        let tap = Tap { link: Some(link.clone()), closes, opened: true };
        let _ = tap.refuses_tab(&url, &page);
        let _ = tap.refuses_leaving(&url, &page);
        let overlay = Overlay { pictures: vec![Some(link)], links: vec![url], ..Overlay::default() };
        let _ = overlay.is_ad(&page);
    }

    #[test]
    fn matcher_never_panics_on_hostile_urls(
        url in hostile_url(),
        page in "\\PC{0,100}",
        t in resource_type(),
    ) {
        let m = Matcher::new(vec![FilterList::new("||ads.example^\n/track/*").unwrap()]).unwrap();
        let _ = m.decide(&RequestInfo::new(url, page, t));
    }

    #[test]
    fn hostile_lists_build_a_matcher_and_valid_webkit_rules(text in list_text()) {
        let list = FilterList::new(text).unwrap();
        Matcher::new(vec![list.clone()]).unwrap();
        let webkit = BlockingStrategy::Declarative(RuleFormat::WebKitContentRules);
        let Compiled::Rules(payload) = compile(webkit, vec![list]).unwrap() else {
            panic!("expected WebKit rules");
        };
        let target = SimulatedWebKitTarget::default();
        prop_assert!(target.apply(&payload).is_ok(), "WebKit would reject the compiled rules");
    }

    #[test]
    fn hostile_lists_compile_to_rules_gecko_accepts(text in list_text()) {
        let gecko = BlockingStrategy::Declarative(RuleFormat::GeckoExtension);
        let Compiled::Rules(payload) = compile(gecko, vec![FilterList::new(text).unwrap()]).unwrap() else {
            panic!("expected Gecko rules");
        };
        let target = SimulatedGeckoTarget::default();
        prop_assert!(target.apply(&payload).is_ok(), "Gecko would reject the compiled rules");
    }

    #[test]
    fn matcher_and_gecko_rules_block_the_same_requests(
        rules in prop::collection::vec(gecko_rule(), 1..8),
        split in 0..8usize,
        requests in prop::collection::vec(gecko_request(), 1..20),
    ) {
        let (first, second) = rules.split_at(split.min(rules.len()));
        let lists = || {
            vec![
                FilterList::new(first.join("\n")).unwrap(),
                FilterList::new(second.join("\n")).unwrap(),
            ]
        };
        let matcher = Matcher::new(lists()).unwrap();
        let gecko = BlockingStrategy::Declarative(RuleFormat::GeckoExtension);
        let Compiled::Rules(payload) = compile(gecko, lists()).unwrap() else {
            panic!("expected Gecko rules");
        };
        let target = SimulatedGeckoTarget::default();
        target.apply(&payload).unwrap();
        for (url, page, t) in requests {
            let per_request = matcher
                .decide(&RequestInfo::new(url.as_str(), page.as_str(), t))
                .blocks();
            let declarative = target.would_block(&url, &page, gecko_name(t));
            prop_assert_eq!(per_request, declarative, "{} from {} ({:?}) rules {:?}", url, page, t, rules);
        }
    }

    #[test]
    fn matcher_and_webkit_rules_block_the_same_requests(
        rules in prop::collection::vec(rule(), 1..8),
        split in 0..8usize,
        requests in prop::collection::vec(request(), 1..20),
    ) {
        // Two lists, as with a list and the fix list that disables some of
        // its rules.
        let (first, second) = rules.split_at(split.min(rules.len()));
        let lists = || {
            vec![
                FilterList::new(first.join("\n")).unwrap(),
                FilterList::new(second.join("\n")).unwrap(),
            ]
        };
        let matcher = Matcher::new(lists()).unwrap();
        let webkit = BlockingStrategy::Declarative(RuleFormat::WebKitContentRules);
        let Compiled::Rules(payload) = compile(webkit, lists()).unwrap() else {
            panic!("expected WebKit rules");
        };
        let target = SimulatedWebKitTarget::default();
        target.apply(&payload).unwrap();
        for (url, page, t) in requests {
            let per_request = matcher
                .decide(&RequestInfo::new(url.as_str(), page.as_str(), t))
                .blocks();
            let declarative = target.would_block(&url, &page, webkit_name(t));
            prop_assert_eq!(per_request, declarative, "{} from {} ({:?})", url, page, t);
        }
    }
}

mod site_exceptions {
    use pb_shields::SiteExceptions;
    use proptest::prelude::*;

    /// Reference: the host is a listed site or a subdomain of one.
    fn naive_covers(sites: &[String], host: &str) -> bool {
        let host = host.strip_prefix("www.").unwrap_or(host);
        sites
            .iter()
            .any(|s| host == s || host.ends_with(&format!(".{s}")))
    }

    proptest! {
        #[test]
        fn lookups_match_a_naive_suffix_check(
            sites in prop::collection::vec("[a-c]{1,2}(\\.[a-c]{1,2}){0,2}", 0..6),
            host in "(www\\.)?[a-c]{1,2}(\\.[a-c]{1,2}){0,3}",
            path in "(/[a-z]{0,4})?",
        ) {
            let set = SiteExceptions::from_hosts(&sites).unwrap();
            let url = format!("https://{host}{path}");
            prop_assert_eq!(set.covers_url(&url), naive_covers(set.hosts(), &host), "{}", url);
        }

        #[test]
        fn arbitrary_urls_never_panic(url in ".{0,100}") {
            let set = SiteExceptions::from_hosts(["a.test"]).unwrap();
            let _ = set.covers_url(&url);
            let _ = set.covers_host(&url);
        }
    }
}

proptest! {
    /// Neither a damaged list nor a strange host may crash the lookup.
    #[test]
    fn any_bytes_and_any_host_are_safe_for_the_dangerous_sites(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        entries in prop::collection::btree_set(any::<u64>(), 1..8),
        host in "\\PC{0,300}",
    ) {
        let _ = DangerousSites::parse(&bytes);
        let mut list = b"PBSITES1".to_vec();
        for e in entries {
            list.extend_from_slice(&e.to_be_bytes());
        }
        let _ = DangerousSites::parse(&list).unwrap().contains(&host);
    }
}
