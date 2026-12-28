//! Redirect stand-ins from signed bundles (ADR 0014), end to end: a
//! `$redirect=` rule blocks the request and, on per-request engines,
//! answers it with a harmless resource from the bundle.

#![allow(clippy::unwrap_used)]

mod support;

use ed25519_dalek::{Signer, SigningKey};
use pb_api::{
    CompiledBundle, Decision, Error, ListCategory, RequestInfo, ResourceType, TrustedKeys,
    bundle_body, bundle_signing_message, compile_bundle,
};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

/// An empty script, `(function(){})();`, and a 1x1 GIF.
const STAND_INS: &str = r#"[
  {"name":"noop.js","aliases":["noopjs"],"kind":{"mime":"application/javascript"},"content":"KGZ1bmN0aW9uKCl7fSkoKTs="},
  {"name":"1x1.gif","aliases":[],"kind":{"mime":"image/gif"},"content":"R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"},
  {"name":"trusted-noop.js","aliases":[],"kind":{"mime":"application/javascript"},"content":"KGZ1bmN0aW9uKCl7fSkoKTs="}
]"#;

const RULES: &str = "\
||analytics.example/ga.js$script,redirect=noop.js
||pixel.example^$image,redirect=1x1.gif
||missing.example/a.js$script,redirect=nothing.js
||trusted.example/a.js$script,redirect=trusted-noop.js
||ads.example^
@@||analytics.example/ga.js$script,domain=allowed.test
";

fn publisher() -> SigningKey {
    SigningKey::from_bytes(&[42; 32])
}

fn keys() -> TrustedKeys {
    TrustedKeys::new(&[publisher().verifying_key().to_bytes()]).unwrap()
}

fn bundle(rules: &str, resources: Option<&str>) -> Vec<u8> {
    let mut lists = vec![(ListCategory::AdsAndTrackers, rules)];
    if let Some(r) = resources {
        lists.push((ListCategory::Resources, r));
    }
    let mut b = bundle_body(1, &lists).unwrap();
    let sig = publisher().sign(&bundle_signing_message(&b));
    b.extend_from_slice(&sig.to_bytes());
    b
}

fn prepare(b: &Browser, bytes: Vec<u8>) -> Result<CompiledBundle, Error> {
    let request = b.core.bundle_request();
    std::thread::spawn(move || compile_bundle(&request, &bytes, &keys()))
        .join()
        .unwrap()
}

fn installed(kind: EngineKind, resources: Option<&str>) -> Browser {
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let compiled = prepare(&b, bundle(RULES, resources)).unwrap();
    b.core.install_bundle(compiled).unwrap();
    b
}

fn decide(b: &Browser, url: &str, page: &str, ty: ResourceType) -> Decision {
    b.core.check_request(&RequestInfo::new(url, page, ty))
}

const PAGE: &str = "https://news.test/";

#[test]
fn a_blocked_tracker_script_is_answered_with_an_empty_script() {
    let b = installed(EngineKind::PerRequest, Some(STAND_INS));
    let d = decide(
        &b,
        "https://analytics.example/ga.js",
        PAGE,
        ResourceType::Script,
    );
    assert_eq!(
        d,
        Decision::Redirect("data:application/javascript;base64,KGZ1bmN0aW9uKCl7fSkoKTs=".into())
    );
    assert!(d.blocks());
}

#[test]
fn a_blocked_pixel_is_answered_with_a_tiny_image() {
    let b = installed(EngineKind::PerRequest, Some(STAND_INS));
    let d = decide(
        &b,
        "https://pixel.example/p?uid=1",
        PAGE,
        ResourceType::Image,
    );
    let Decision::Redirect(url) = d else {
        panic!("expected a redirect, got {d:?}");
    };
    assert!(url.starts_with("data:image/gif;base64,"));
}

#[test]
fn without_the_named_resource_the_request_is_simply_blocked() {
    let b = installed(EngineKind::PerRequest, Some(STAND_INS));
    let missing = decide(
        &b,
        "https://missing.example/a.js",
        PAGE,
        ResourceType::Script,
    );
    assert_eq!(missing, Decision::Block);
    // Privileged resources are dropped, so their rules just block.
    let trusted = decide(
        &b,
        "https://trusted.example/a.js",
        PAGE,
        ResourceType::Script,
    );
    assert_eq!(trusted, Decision::Block);
}

#[test]
fn a_bundle_without_resources_blocks_instead_of_redirecting() {
    let b = installed(EngineKind::PerRequest, None);
    assert_eq!(
        decide(
            &b,
            "https://analytics.example/ga.js",
            PAGE,
            ResourceType::Script
        ),
        Decision::Block
    );
}

#[test]
fn exceptions_and_unrelated_requests_are_allowed() {
    let b = installed(EngineKind::PerRequest, Some(STAND_INS));
    assert_eq!(
        decide(
            &b,
            "https://analytics.example/ga.js",
            "https://allowed.test/",
            ResourceType::Script
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(&b, "https://cdn.test/app.js", PAGE, ResourceType::Script),
        Decision::Allow
    );
    // Plain block rules still block.
    assert_eq!(
        decide(&b, "https://ads.example/a.js", PAGE, ResourceType::Script),
        Decision::Block
    );
}

#[test]
fn shields_off_for_a_site_allows_its_trackers_unchanged() {
    let mut b = installed(EngineKind::PerRequest, Some(STAND_INS));
    let mut off = b.core.site_exceptions().clone();
    off.insert("news.test").unwrap();
    b.core.set_site_exceptions(off).unwrap();
    assert_eq!(
        decide(
            &b,
            "https://analytics.example/ga.js",
            PAGE,
            ResourceType::Script
        ),
        Decision::Allow
    );
}

#[test]
fn the_shared_matcher_on_a_network_thread_serves_redirects_too() {
    let b = installed(EngineKind::PerRequest, Some(STAND_INS));
    let shared = b.core.request_matcher().unwrap();
    let d = std::thread::spawn(move || {
        shared.decide(&RequestInfo::new(
            "https://analytics.example/ga.js",
            PAGE,
            ResourceType::Script,
        ))
    })
    .join()
    .unwrap();
    assert!(matches!(d, Decision::Redirect(_)));
}

#[test]
fn declarative_engines_block_redirect_rules() {
    let b = installed(EngineKind::WebKit, Some(STAND_INS));
    assert!(
        b.webkit
            .would_block("https://analytics.example/ga.js", PAGE, "script")
    );
    assert!(
        b.webkit
            .would_block("https://pixel.example/p", PAGE, "image")
    );
}

#[test]
fn a_redirect_rule_without_a_blocking_rule_changes_nothing() {
    let rules = "||cdn.test/lib.js$script,redirect-rule=noop.js\n";
    let mut b = Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    );
    let compiled = prepare(&b, bundle(rules, Some(STAND_INS))).unwrap();
    b.core.install_bundle(compiled).unwrap();
    assert_eq!(
        decide(&b, "https://cdn.test/lib.js", PAGE, ResourceType::Script),
        Decision::Allow
    );
}

#[test]
fn decision_debug_output_shows_no_body() {
    let d = Decision::Redirect("data:text/plain;base64,c2VjcmV0".into());
    assert_eq!(format!("{d:?}"), "Redirect(31 bytes)");
}
