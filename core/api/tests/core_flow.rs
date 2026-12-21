//! End-to-end tests of the core against fake ports.

use std::sync::Arc;

use pb_api::{BlockingStrategy, Command, Core, EngineCapabilities, Error, PrivacyPolicy};
use pb_ports::RuleFormat;
use pb_ports::fakes::{EngineCall, FakeEngine, RecordingShieldsTarget};

fn webkit_like() -> (Arc<FakeEngine>, RecordingShieldsTarget) {
    let caps = EngineCapabilities {
        declarative_rules: true,
        private_sessions: true,
        ..EngineCapabilities::default()
    };
    (
        Arc::new(FakeEngine::with_capabilities(caps)),
        RecordingShieldsTarget::new(vec![RuleFormat::WebKitContentRules]),
    )
}

#[test]
fn opening_a_tab_with_tracking_params_loads_the_cleaned_url() {
    let (engine, target) = webkit_like();
    let mut core = Core::new(engine.clone(), &target, PrivacyPolicy::default()).unwrap();

    let snap = core
        .dispatch(Command::OpenTab {
            url: Some("https://news.test/a?id=1&utm_source=x&fbclid=y".into()),
            private: false,
        })
        .unwrap();

    let id = snap.active().unwrap();
    assert_eq!(
        snap.tabs()[0].url.as_deref(),
        Some("https://news.test/a?id=1")
    );
    assert_eq!(
        engine.calls(),
        vec![
            EngineCall::Open { id, private: false },
            EngineCall::Load(id, "https://news.test/a?id=1".into()),
        ]
    );
}

#[test]
fn link_cleaning_can_be_turned_off() {
    let (engine, target) = webkit_like();
    let policy = PrivacyPolicy {
        strip_tracking_params: false,
        ..PrivacyPolicy::default()
    };
    let mut core = Core::new(engine, &target, policy).unwrap();
    let url = "https://news.test/?utm_source=x";
    let snap = core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap();
    assert_eq!(snap.tabs()[0].url.as_deref(), Some(url));
}

#[test]
fn closing_a_tab_closes_it_in_the_engine() {
    let (engine, target) = webkit_like();
    let mut core = Core::new(engine.clone(), &target, PrivacyPolicy::default()).unwrap();
    let id = core
        .dispatch(Command::OpenTab {
            url: None,
            private: true,
        })
        .unwrap()
        .active()
        .unwrap();

    let snap = core.dispatch(Command::CloseTab(id)).unwrap();

    assert!(snap.tabs().is_empty());
    assert!(engine.open_tabs().is_empty());
}

#[test]
fn invalid_url_is_rejected_before_reaching_state_or_engine() {
    let (engine, target) = webkit_like();
    let mut core = Core::new(engine.clone(), &target, PrivacyPolicy::default()).unwrap();
    let err = core
        .dispatch(Command::OpenTab {
            url: Some("not a url".into()),
            private: false,
        })
        .unwrap_err();
    assert!(matches!(err, Error::Privacy(_)));
    assert!(core.snapshot().tabs().is_empty());
    assert!(engine.calls().is_empty());
}

#[test]
fn core_picks_blocking_strategy_from_engine_capabilities() {
    let (engine, target) = webkit_like();
    let core = Core::new(engine, &target, PrivacyPolicy::default()).unwrap();
    assert_eq!(
        core.blocking_strategy(),
        BlockingStrategy::Declarative(RuleFormat::WebKitContentRules)
    );
}

#[test]
fn core_refuses_to_start_without_content_blocking() {
    let engine = Arc::new(FakeEngine::default());
    let target = RecordingShieldsTarget::new(vec![RuleFormat::WebKitContentRules]);
    let err = Core::new(engine, &target, PrivacyPolicy::default()).err();
    assert!(matches!(err, Some(Error::Shields(_))));
}
