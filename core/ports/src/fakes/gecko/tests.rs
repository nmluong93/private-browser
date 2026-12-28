use super::*;

fn target(json: &str) -> Result<SimulatedGeckoTarget, PortError> {
    let t = SimulatedGeckoTarget::default();
    t.apply(&RulePayload {
        format: RuleFormat::GeckoExtension,
        bytes: json.as_bytes().to_vec(),
    })?;
    Ok(t)
}

const PAGE: &str = "https://news.example/story";

#[test]
fn the_highest_priority_rule_decides() {
    let t = target(
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example^"}},
            {"id":2,"priority":2,"action":{"type":"allow"},"condition":{"urlFilter":"||ads.example/ok"}},
            {"id":3,"priority":3,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example/ok/bad"}}]"#,
    )
    .unwrap();
    assert!(t.would_block("https://ads.example/x.js", PAGE, "script"));
    assert!(t.would_block("https://sub.ads.example/x.js", PAGE, "script"));
    assert!(!t.would_block("https://notads.example/x.js", PAGE, "script"));
    assert!(!t.would_block("https://ads.example/ok/x.js", PAGE, "script"));
    assert!(t.would_block("https://ads.example/ok/bad.js", PAGE, "script"));
    assert!(
        !t.would_block("https://ads.example/", "", "main_frame"),
        "rules without types skip main_frame"
    );
}

#[test]
fn allow_all_requests_covers_the_page_below_its_priority() {
    let t = target(
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example^"}},
            {"id":2,"priority":3,"action":{"type":"block"},"condition":{"urlFilter":"||evil.example^"}},
            {"id":9,"priority":2,"action":{"type":"allowAllRequests"},
             "condition":{"requestDomains":["news.example"],"resourceTypes":["main_frame","sub_frame"]}}]"#,
    )
    .unwrap();
    assert!(!t.would_block("https://ads.example/x.js", PAGE, "script"));
    assert!(t.would_block("https://evil.example/x.js", PAGE, "script"));
    assert!(t.would_block(
        "https://ads.example/x.js",
        "https://other.example/",
        "script"
    ));
}

#[test]
fn conditions_follow_dnr() {
    let t = target(
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||w.example^",
             "domainType":"thirdParty","resourceTypes":["script"],
             "initiatorDomains":["news.example"],"excludedInitiatorDomains":["a.news.example"]}},
            {"id":2,"action":{"type":"block"},"condition":{"urlFilter":"/ads/*.gif|",
             "excludedResourceTypes":["image"],"excludedRequestDomains":["ok.example"]}}]"#,
    )
    .unwrap();
    assert!(t.would_block("https://w.example/a.js", PAGE, "script"));
    assert!(!t.would_block("https://w.example/a.js", PAGE, "image"));
    assert!(!t.would_block("https://w.example/a.js", "https://w.example/", "script"));
    assert!(!t.would_block(
        "https://w.example/a.js",
        "https://a.news.example/",
        "script"
    ));
    assert!(!t.would_block("https://w.example/a.js", "https://other.example/", "script"));
    assert!(t.would_block("https://x.example/ads/1.gif", PAGE, "xmlhttprequest"));
    assert!(!t.would_block("https://x.example/ads/1.gif?x", PAGE, "xmlhttprequest"));
    assert!(!t.would_block("https://x.example/ads/1.gif", PAGE, "image"));
    assert!(!t.would_block("https://ok.example/ads/1.gif", PAGE, "other"));
}

#[test]
fn only_excluded_types_still_match_pages() {
    let t = target(
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||a.example^","excludedResourceTypes":["image"]}}]"#,
    )
    .unwrap();
    assert!(t.would_block("https://a.example/", PAGE, "main_frame"));
    assert!(!t.would_block("https://a.example/x.png", PAGE, "image"));
}

#[test]
fn allow_all_requests_on_a_frame_covers_what_the_frame_loads() {
    let t = target(
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.example^"}},
           {"id":2,"priority":4,"action":{"type":"allowAllRequests"},"condition":{"requestDomains":["video.example"],"resourceTypes":["sub_frame"]}},
           {"id":3,"priority":4,"action":{"type":"allowAllRequests"},"condition":{"requestDomains":["shop.example"],"resourceTypes":["main_frame"]}}]"#,
    )
    .unwrap();
    let ad = "https://ads.example/x.js";
    let video = Some("https://video.example/embed");
    assert!(!t.would_block_in_frame(ad, PAGE, video, "script"));
    let shop = Some("https://shop.example/embed");
    assert!(t.would_block_in_frame(ad, PAGE, shop, "script"));
    assert!(!t.would_block(ad, "https://shop.example/", "script"));
}

#[test]
fn what_gecko_refuses_is_refused_and_keeps_old_rules() {
    for bad in [
        "nope",
        "{}",
        r#"[{"id":0,"action":{"type":"block"},"condition":{"urlFilter":"a"}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"a"}},{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"b"}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||*a"}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":""}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"resourceTypes":[]}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"regexFilter":"("}}]"#,
        r#"[{"id":1,"action":{"type":"allowAllRequests"},"condition":{"resourceTypes":["script"]}}]"#,
        r#"[{"id":1,"action":{"type":"teleport"},"condition":{}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"initiatorDomains":[""]}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"requestDomains":["a.example:80"]}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"requestDomains":["A.example"]}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"regexFilter":"(?i)ads"}}]"#,
        r#"[{"id":1,"action":{"type":"block"},"condition":{"regexFilter":"(?P<n>ads)"}}]"#,
    ] {
        assert!(target(bad).is_err(), "{bad}");
    }
    let t =
        target(r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"a"}}]"#).unwrap();
    let bad = RulePayload {
        format: RuleFormat::GeckoExtension,
        bytes: b"[1]".to_vec(),
    };
    assert!(t.apply(&bad).is_err());
    assert_eq!(t.rule_count(), 1);
    let webkit = RulePayload {
        format: RuleFormat::WebKitContentRules,
        bytes: b"[]".to_vec(),
    };
    assert_eq!(t.apply(&webkit), Err(PortError::Unsupported));
}

#[test]
fn separators_and_anchors_follow_the_pattern_syntax() {
    let re = url_filter_regex("||a.example^", false).unwrap();
    assert!(re.is_match("https://a.example/"));
    assert!(re.is_match("https://a.example"));
    assert!(re.is_match("http://x.A.EXAMPLE:8080/"));
    assert!(!re.is_match("https://a.example.evil/"));
    assert!(!re.is_match("https://ba.example/"));
    let start = url_filter_regex("|https://x", true).unwrap();
    assert!(start.is_match("https://x.example/"));
    assert!(!start.is_match("http://y/?https://x"));
    assert!(!start.is_match("HTTPS://X.example/"));
}
