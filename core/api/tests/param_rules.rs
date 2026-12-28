//! Tracking parameters named by the filter lists' `$removeparam` rules
//! come off page addresses on every engine (ADR 0017).

#![allow(clippy::unwrap_used)]

mod support;

use ed25519_dalek::{Signer, SigningKey};
use pb_api::{
    Command, ListCategory, PrivacyPolicy, TabId, TrustedKeys, bundle_body, bundle_signing_message,
    compile_bundle,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

const KINDS: [EngineKind; 2] = [EngineKind::PerRequest, EngineKind::WebKit];
const LIST: &str = "||ads.example^\n$removeparam=gad_source\n||shop.example^$removeparam=ref_src\n";

fn with_rules(kind: EngineKind) -> Browser {
    let key = SigningKey::from_bytes(&[42; 32]);
    let keys = TrustedKeys::new(&[key.verifying_key().to_bytes()]).unwrap();
    let mut bytes = bundle_body(1, &[(ListCategory::AdsAndTrackers, LIST)]).unwrap();
    let sig = key.sign(&bundle_signing_message(&bytes));
    bytes.extend_from_slice(&sig.to_bytes());
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let compiled = compile_bundle(&b.core.bundle_request(), &bytes, &keys).unwrap();
    b.core.install_bundle(compiled).unwrap();
    b
}

fn open(b: &mut Browser, url: &str) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap()
}

fn loaded(b: &Browser) -> Option<String> {
    b.engine.calls().into_iter().rev().find_map(|c| match c {
        EngineCall::Load(_, url) => Some(url),
        _ => None,
    })
}

#[test]
fn list_parameters_come_off_addresses_the_core_loads_on_every_engine() {
    for kind in KINDS {
        let mut b = with_rules(kind);
        let t = open(
            &mut b,
            "https://news.example/a?gad_source=1&id=7&utm_source=x",
        );
        // Built-in cleaning took utm_source; the list took gad_source.
        assert_eq!(
            loaded(&b).as_deref(),
            Some("https://news.example/a?id=7"),
            "{kind:?}"
        );
        b.core
            .dispatch(Command::Navigate {
                tab: t,
                url: "https://shop.example/item?ref_src=tw".into(),
            })
            .unwrap();
        assert_eq!(loaded(&b).as_deref(), Some("https://shop.example/item"));
        b.core
            .submit_address_bar("https://a.example/?gad_source=2", Some(t), false)
            .unwrap();
        assert_eq!(loaded(&b).as_deref(), Some("https://a.example/"));
    }
}

#[test]
fn shells_clean_links_the_page_follows() {
    let mut b = with_rules(EngineKind::WebKit);
    let t = open(&mut b, "https://news.example/");
    assert_eq!(
        b.core
            .clean_link(
                t,
                "https://shop.example/x?ref_src=tw&q=1",
                "https://news.example/"
            )
            .as_deref(),
        Some("https://shop.example/x?q=1")
    );
    assert_eq!(
        b.core
            .clean_link(t, "https://a.example/?fbclid=1", "")
            .as_deref(),
        Some("https://a.example/"),
        "built-in parameters too"
    );
    // Nothing to remove: let the navigation go on, even if the parser
    // would spell the address differently.
    assert_eq!(b.core.clean_link(t, "https://A.example/?q=1", ""), None);
    assert_eq!(b.core.clean_link(t, "https://a.example/", ""), None);
    assert_eq!(
        b.core.clean_link(t, "javascript:alert(1)?gad_source=1", ""),
        None
    );
}

#[test]
fn nothing_is_cleaned_when_the_user_turned_it_off() {
    let mut b = with_rules(EngineKind::PerRequest);
    b.core
        .set_policy(PrivacyPolicy {
            strip_tracking_params: false,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let t = open(&mut b, "https://news.example/?gad_source=1");
    assert_eq!(
        loaded(&b).as_deref(),
        Some("https://news.example/?gad_source=1")
    );
    assert_eq!(
        b.core
            .clean_link(t, "https://news.example/?gad_source=1", ""),
        None
    );
}

#[test]
fn list_rules_respect_shields_off_for_the_site() {
    let mut b = with_rules(EngineKind::PerRequest);
    b.core
        .set_site_exceptions(pb_api::SiteExceptions::from_hosts(["shop.example"]).unwrap())
        .unwrap();
    open(
        &mut b,
        "https://shop.example/item?gad_source=1&utm_source=x",
    );
    // Built-in link cleaning is a privacy setting, not part of shields.
    assert_eq!(
        loaded(&b).as_deref(),
        Some("https://shop.example/item?gad_source=1")
    );
}

#[test]
fn without_a_bundle_only_built_in_cleaning_applies() {
    let mut b = Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    );
    open(&mut b, "https://news.example/?gad_source=1&utm_source=x");
    assert_eq!(
        loaded(&b).as_deref(),
        Some("https://news.example/?gad_source=1")
    );
}

/// What a shell does with `clean_link`'s answer: cancel, then load the
/// clean address in the same tab.
fn follow(b: &mut Browser, tab: TabId, url: &str) -> Option<String> {
    let clean = b.core.clean_link(tab, url, "")?;
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: clean.clone(),
        })
        .unwrap();
    Some(clean)
}

#[test]
fn a_site_that_redirects_back_is_let_through_instead_of_looping() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://news.example/");
    let dirty = "https://shop.example/x?ref_src=tw";
    assert_eq!(
        follow(&mut b, t, dirty).as_deref(),
        Some("https://shop.example/x")
    );
    // The server answers the clean address with a redirect back to the
    // parameter: it goes through.
    assert_eq!(b.core.clean_link(t, dirty, ""), None);
    // Other tabs are not affected.
    let other = open(&mut b, "https://news.example/");
    assert!(b.core.clean_link(other, dirty, "").is_some());
}

#[test]
fn a_redirect_back_with_a_fresh_value_each_time_stops_too() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://news.example/");
    assert!(follow(&mut b, t, "https://shop.example/x?ref_src=n1").is_some());
    assert_eq!(
        b.core
            .clean_link(t, "https://shop.example/x?ref_src=n2", ""),
        None
    );
}

#[test]
fn the_same_link_tapped_again_later_is_cleaned_again() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://news.example/");
    let dirty = "https://shop.example/x?ref_src=tw";
    assert!(follow(&mut b, t, dirty).is_some());
    // The clean page loads; later the user taps the same link again.
    b.core
        .handle_engine_event(pb_api::EngineEvent::LoadFinished(t));
    assert_eq!(
        b.core.clean_link(t, dirty, "").as_deref(),
        Some("https://shop.example/x")
    );
    // A failed load ends it too, as does another navigation.
    b.core
        .dispatch(Command::Navigate {
            tab: t,
            url: "https://shop.example/x".into(),
        })
        .unwrap();
    b.core.handle_engine_event(pb_api::EngineEvent::LoadFailed {
        tab: t,
        error: pb_api::LoadError::Offline,
    });
    assert!(b.core.clean_link(t, dirty, "").is_some());
    b.core
        .dispatch(Command::Navigate {
            tab: t,
            url: "https://elsewhere.example/".into(),
        })
        .unwrap();
    assert!(b.core.clean_link(t, dirty, "").is_some());
}

#[test]
fn very_long_links_are_left_alone() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://news.example/");
    let long = format!(
        "https://shop.example/x?ref_src=tw&p={}",
        "x".repeat(64 * 1024)
    );
    assert_eq!(b.core.clean_link(t, &long, ""), None);
}

#[test]
fn followed_links_keep_built_in_cleaning_where_shields_are_off() {
    let mut b = with_rules(EngineKind::PerRequest);
    b.core
        .set_site_exceptions(pb_api::SiteExceptions::from_hosts(["shop.example"]).unwrap())
        .unwrap();
    let t = open(&mut b, "https://news.example/");
    assert_eq!(
        b.core
            .clean_link(t, "https://shop.example/x?ref_src=tw&fbclid=1", "")
            .as_deref(),
        Some("https://shop.example/x?ref_src=tw")
    );
}

#[test]
fn pages_allowed_over_plain_http_are_cleaned_too() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "http://old.example/");
    b.core
        .handle_engine_event(pb_api::EngineEvent::LoadStarted(t));
    b.core.handle_engine_event(pb_api::EngineEvent::LoadFailed {
        tab: t,
        error: pb_api::LoadError::TimedOut,
    });
    b.core.continue_over_http(t).unwrap();
    b.core
        .dispatch(Command::Navigate {
            tab: t,
            url: "http://old.example/page?gad_source=1&id=2".into(),
        })
        .unwrap();
    assert_eq!(loaded(&b).as_deref(), Some("http://old.example/page?id=2"));
}

#[test]
fn regression_an_http_link_redirecting_back_does_not_loop_after_the_upgrade() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://news.example/");
    let dirty = "http://shop.example/x?ref_src=tw";
    // The core upgrades the clean address when the shell loads it.
    assert_eq!(
        follow(&mut b, t, dirty).as_deref(),
        Some("http://shop.example/x")
    );
    assert_eq!(loaded(&b).as_deref(), Some("https://shop.example/x"));
    assert_eq!(b.core.clean_link(t, dirty, ""), None);
}

#[test]
fn a_page_adding_a_parameter_to_its_own_address_is_let_through() {
    let mut b = with_rules(EngineKind::PerRequest);
    let t = open(&mut b, "https://shop.example/x");
    b.core
        .handle_engine_event(pb_api::EngineEvent::LoadFinished(t));
    assert_eq!(
        b.core.clean_link(
            t,
            "https://shop.example/x?ref_src=me",
            "https://shop.example/x"
        ),
        None
    );
}

#[test]
fn regression_install_rules_drops_previous_bundles_param_rules() {
    for kind in KINDS {
        let mut b = with_rules(kind);
        let t = open(&mut b, "https://news.example/");
        assert!(
            b.core
                .clean_link(t, "https://a.example/?gad_source=1", "")
                .is_some()
        );
        let lists = vec![pb_api::FilterList::new("||other.example^\n").unwrap()];
        let compiled = pb_api::compile(b.core.blocking_strategy(), lists).unwrap();
        b.core.install_rules(compiled).unwrap();
        assert_eq!(
            b.core.clean_link(t, "https://a.example/?gad_source=1", ""),
            None,
            "{kind:?}"
        );
    }
}
