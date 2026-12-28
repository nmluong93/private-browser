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
    let r = one("||a.example^$xhr,~third-party,denyallow=b.example|c.example");
    assert_eq!(r["condition"]["resourceTypes"], json!(["xmlhttprequest"]));
    assert_eq!(r["condition"]["domainType"], "firstParty");
    assert_eq!(r["condition"]["isUrlFilterCaseSensitive"], false);
    let case = one("/AdBanner[0-9]/$match-case");
    assert_eq!(case["condition"]["regexFilter"], "AdBanner[0-9]");
    assert_eq!(case["condition"]["isUrlFilterCaseSensitive"], true);
    assert_eq!(
        r["condition"]["excludedRequestDomains"],
        json!(["b.example", "c.example"])
    );
    let not = one("||a.example^$~image,~font");
    assert_eq!(
        not["condition"]["excludedResourceTypes"],
        json!(["font", "image", "main_frame"])
    );
    let wild = one("||*/ads/*");
    assert_eq!(wild["condition"]["urlFilter"], "/ads/");
    let to = one("*$script,to=ads.example|~ok.ads.example,domain=news.example");
    assert!(to["condition"].get("urlFilter").is_none());
    assert_eq!(to["condition"]["requestDomains"], json!(["ads.example"]));
}

#[test]
fn regression_negated_types_never_block_pages() {
    // DNR matches `main_frame` when only excluded types are given.
    for text in ["||a.example^$~image", "@@||a.example^$~script"] {
        let r = one(text);
        let not = r["condition"]["excludedResourceTypes"].as_array().unwrap();
        assert!(not.contains(&json!("main_frame")), "{text}");
    }
    let all = one("||a.example^$all,~script");
    let types = all["condition"]["resourceTypes"].as_array().unwrap();
    assert!(!types.contains(&json!("script")));
    assert!(all["condition"].get("excludedResourceTypes").is_none());
    assert!(rules("||a.example^$script,~script").is_empty());
}

#[test]
fn regression_wildcard_before_host_anchor_is_not_left_as_a_rejected_filter() {
    assert_eq!(one("||**ads")["condition"]["urlFilter"], "ads");
    // `adblock` reads a `||` after `*` as text, so the rule matches nothing.
    for text in ["*||*ads", "**||**ads", "*|ads"] {
        assert!(rules(text).is_empty(), "{text}");
    }
}

#[test]
fn regression_domains_gecko_refuses_never_reach_it() {
    for text in [
        "||a.example^$domain=~",
        "||a.example^$domain=a.example:80",
        "||a.example^$domain=a?b",
        "||a.example^$domain=a..example",
        "||a.example^$domain=a.example|~b.*",
        "||a.example^$denyallow=b.*",
        "@@||a.example^$domain=~b.*",
    ] {
        assert!(rules(text).is_empty(), "{text}");
    }
    let ip = one("||a.example^$domain=10.0.0.1|[::1]");
    assert_eq!(
        ip["condition"]["initiatorDomains"],
        json!(["10.0.0.1", "[::1]"])
    );
}

#[test]
fn rules_keep_the_domains_gecko_can_express_and_only_get_narrower() {
    let ex = one("@@||cdn.example^$domain=a.example|google.*");
    assert_eq!(ex["condition"]["initiatorDomains"], json!(["a.example"]));
    let block = one("||ads.example^$domain=a.example|b.*");
    assert_eq!(block["condition"]["initiatorDomains"], json!(["a.example"]));
    assert!(rules("@@||cdn.example^$domain=google.*").is_empty());
}

#[test]
fn regex_slots_go_to_exceptions_first() {
    let mut text: String = (0..MAX_GECKO_REGEX_RULES)
        .map(|n| format!("/ads{n}[0-9]+/\n"))
        .collect();
    text.push_str("@@/ok[0-9]+/\n");
    let r = rules(&text);
    assert_eq!(r.len(), MAX_GECKO_REGEX_RULES);
    assert!(r.iter().any(|v| v["action"]["type"] == "allow"));
}

#[test]
fn regression_match_case_without_a_regex_is_left_out_like_adblock_does() {
    assert!(rules("/AdBanner$match-case").is_empty());
}

#[test]
fn regression_regex_syntax_only_rust_reads_is_left_out() {
    for text in [
        "/(?i)ads/",
        "/(?P<n>ads)/",
        "/\\Aads/",
        "/[[:alpha:]]ads/",
        "/\\pLads/",
    ] {
        assert!(rules(text).is_empty(), "{text}");
    }
    assert_eq!(one("/(?:ad|banner)s\\d/").as_object().unwrap().len(), 4);
}

#[test]
fn regression_badfilter_matches_whatever_the_domain_order() {
    let r = rules(
        "||a.example^$domain=b.example|c.example\n||a.example^$domain=c.example|b.example,badfilter",
    );
    assert!(r.is_empty());
}

#[test]
fn regression_site_exceptions_cover_only_the_top_page() {
    let mut ex = SiteExceptions::new();
    ex.insert("news.example").unwrap();
    let out = append_site_exceptions(b"[]", &ex).unwrap();
    let r: Vec<Value> = serde_json::from_slice(&out).unwrap();
    assert_eq!(r[0]["condition"]["resourceTypes"], json!(["main_frame"]));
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

#[test]
fn regression_hash_inside_an_anchored_network_rule_is_not_cosmetic() {
    // `adblock` reads lines starting with `|` as network rules.
    let r = one("||a.example/x##y");
    assert_eq!(r["condition"]["urlFilter"], "||a.example/x##y");
    assert!(rules("a.example##.ad").is_empty());
    assert!(rules("a.example$$script").is_empty());
}

#[test]
fn regression_a_repeated_regex_takes_one_slot() {
    let mut text = "/dup[0-9]/\n".repeat(5);
    text.extend((0..MAX_GECKO_REGEX_RULES).map(|n| format!("/ads{n}[0-9]+/\n")));
    let r = rules(&text);
    assert_eq!(r.len(), MAX_GECKO_REGEX_RULES);
    assert_eq!(r[0]["condition"]["regexFilter"], "dup[0-9]");
    assert_eq!(
        r.last().unwrap()["condition"]["regexFilter"],
        "ads998[0-9]+"
    );
}
