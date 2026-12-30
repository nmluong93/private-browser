//! Installing filter rules and deciding requests through the core.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_api::{
    BlockingStrategy, Compiled, Core, Decision, Error, FilterList, Overlay, PrivacyPolicy,
    RequestInfo, ResourceType, SiteExceptions, Tap, compile,
};
use pb_ports::fakes::{FakeEngine, RecordingShieldsTarget, SimulatedWebKitTarget};
use pb_ports::{RuleFormat, RulePayload};
use support::{EngineKind, caps};

fn lists() -> Vec<FilterList> {
    vec![FilterList::new("||ads.example^").unwrap()]
}

fn ad() -> RequestInfo {
    RequestInfo::new(
        "https://ads.example/a.js",
        "https://news.example/",
        ResourceType::Script,
    )
}

fn per_request_core() -> Core {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(EngineKind::PerRequest)));
    let target = Arc::new(RecordingShieldsTarget::new(vec![
        RuleFormat::PerRequestMatcher,
    ]));
    Core::new(engine, target, PrivacyPolicy::default()).unwrap()
}

fn webkit_core() -> (Arc<SimulatedWebKitTarget>, Core) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(EngineKind::WebKit)));
    let target = Arc::new(SimulatedWebKitTarget::default());
    let core = Core::new(engine, target.clone(), PrivacyPolicy::default()).unwrap();
    (target, core)
}

#[test]
fn per_request_core_blocks_after_rules_are_installed() {
    let mut core = per_request_core();
    assert_eq!(core.check_request(&ad()), Decision::Allow);
    let compiled = compile(core.blocking_strategy(), lists()).unwrap();
    core.install_rules(compiled).unwrap();
    assert_eq!(core.check_request(&ad()), Decision::Block);
}

#[test]
fn hijacked_taps_and_ad_windows_are_stopped_until_shields_are_off_for_the_site() {
    let mut core = per_request_core();
    core.install_rules(compile(BlockingStrategy::PerRequest, lists()).unwrap())
        .unwrap();
    let matcher = core.request_matcher().unwrap();
    // An address no list knows.
    let (page, other) = ("https://news.example/", "https://unknown.test/");
    let closing = Tap {
        closes: true,
        ..Tap::default()
    };
    let window = Overlay {
        pictures: vec![Some(other.into())],
        links: vec![other.into()],
        ..Overlay::default()
    };
    let answers = || {
        [
            matcher.refuses_tab(other, page, &Tap::default()),
            matcher.refuses_leaving(other, page, &closing),
            matcher.is_ad_overlay(page, &window),
        ]
    };
    assert_eq!(answers(), [true; 3]);
    core.set_site_exceptions(SiteExceptions::from_hosts(["news.example"]).unwrap())
        .unwrap();
    assert_eq!(answers(), [false; 3]);
}

#[test]
fn request_matcher_can_be_shared_with_another_thread() {
    let mut core = per_request_core();
    core.install_rules(compile(BlockingStrategy::PerRequest, lists()).unwrap())
        .unwrap();
    let matcher = core.request_matcher().unwrap();
    let decision = std::thread::spawn(move || matcher.decide(&ad()))
        .join()
        .unwrap();
    assert_eq!(decision, Decision::Block);
}

#[test]
fn a_network_thread_handle_sees_later_rule_updates() {
    let mut core = per_request_core();
    let handle = core.request_matcher().unwrap();
    assert_eq!(handle.decide(&ad()), Decision::Allow);
    core.install_rules(compile(BlockingStrategy::PerRequest, lists()).unwrap())
        .unwrap();
    assert_eq!(handle.decide(&ad()), Decision::Block);
    let other = vec![FilterList::new("||tracker.example^").unwrap()];
    core.install_rules(compile(BlockingStrategy::PerRequest, other).unwrap())
        .unwrap();
    assert_eq!(handle.decide(&ad()), Decision::Allow);
}

#[test]
fn webkit_core_hands_compiled_rules_to_the_engine() {
    let (target, mut core) = webkit_core();
    let compiled = compile(core.blocking_strategy(), lists()).unwrap();
    core.install_rules(compiled).unwrap();
    assert!(target.would_block(
        "https://ads.example/a.js",
        "https://news.example/",
        "script"
    ));
    assert_eq!(
        core.check_request(&ad()),
        Decision::Allow,
        "declarative engines block inside the engine, not through the core"
    );
    assert!(core.request_matcher().is_none());
}

#[test]
fn rules_for_another_strategy_are_rejected() {
    let mut core = per_request_core();
    let webkit = compile(
        BlockingStrategy::Declarative(RuleFormat::WebKitContentRules),
        lists(),
    )
    .unwrap();
    assert_eq!(
        core.install_rules(webkit).err(),
        Some(Error::Shields(pb_api::ShieldsError::StrategyMismatch))
    );
    assert_eq!(core.check_request(&ad()), Decision::Allow);
}

#[test]
fn engine_rejecting_rules_keeps_the_previous_rules() {
    let (target, mut core) = webkit_core();
    core.install_rules(compile(core.blocking_strategy(), lists()).unwrap())
        .unwrap();
    let before = target.rule_count();
    let broken = Compiled::Rules(RulePayload {
        format: RuleFormat::WebKitContentRules,
        bytes: b"[{]".to_vec(),
    });
    assert!(matches!(core.install_rules(broken), Err(Error::Port(_))));
    assert_eq!(target.rule_count(), before);
    assert!(target.would_block(
        "https://ads.example/a.js",
        "https://news.example/",
        "script"
    ));
}

#[test]
fn installing_new_rules_replaces_the_old_ones() {
    let mut core = per_request_core();
    core.install_rules(compile(BlockingStrategy::PerRequest, lists()).unwrap())
        .unwrap();
    let other = vec![FilterList::new("||tracker.example^").unwrap()];
    core.install_rules(compile(BlockingStrategy::PerRequest, other).unwrap())
        .unwrap();
    assert_eq!(core.check_request(&ad()), Decision::Allow);
}

#[test]
fn filter_list_limits_are_exported_for_shells() {
    let at_limit = "!".repeat(pb_api::MAX_LIST_BYTES);
    assert!(pb_api::FilterList::new(at_limit).is_ok());
    let over = "!".repeat(pb_api::MAX_LIST_BYTES + 1);
    assert!(matches!(
        pb_api::FilterList::new(over),
        Err(pb_api::ShieldsError::ListTooLarge { .. })
    ));
    let too_many = vec![pb_api::FilterList::new("").unwrap(); pb_api::MAX_LISTS + 1];
    assert!(pb_api::compile(pb_api::BlockingStrategy::PerRequest, too_many).is_err());
}
