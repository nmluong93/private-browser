//! The bindings' Rust side, driven as a shell would drive it: foreign
//! adapters in, records and errors out.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{
    AddressKind, BlockingKind, BrowserCommand, BrowserCore, BrowserError, EngineEventInfo,
    ResourceKind, RuleFormatKind, SearchEngineKind, default_policy,
};
use pb_ports::fakes::{EngineCall, FakeEngine, SimulatedWebKitTarget};
use support::{EngineFake, PerRequestFake, WebKitFake, caps};

const FILTERS: &str = "||ads.example^\n";

fn webkit() -> (
    Arc<FakeEngine>,
    Arc<SimulatedWebKitTarget>,
    Arc<BrowserCore>,
) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(false)));
    let target = Arc::new(SimulatedWebKitTarget::default());
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(WebKitFake(target.clone())),
        default_policy(),
    )
    .unwrap();
    (engine, target, core)
}

fn per_request() -> (Arc<FakeEngine>, Arc<BrowserCore>) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    (engine, core)
}

#[test]
fn a_shell_can_browse_through_the_bindings() {
    let (engine, _, core) = webkit();
    let snap = core
        .submit_address_bar("news.example/a?utm_source=x".into(), None, false)
        .unwrap();
    let tab = snap.active.unwrap();
    assert_eq!(snap.tabs[0].url.as_deref(), Some("https://news.example/a"));
    assert!(snap.tabs[0].loading);

    core.dispatch(BrowserCommand::Navigate {
        tab,
        url: "https://news.example/b".into(),
    })
    .unwrap();
    assert!(core.handle_engine_event(EngineEventInfo::HistoryChanged {
        tab,
        can_go_back: true,
        can_go_forward: false,
    }));
    assert!(core.handle_engine_event(EngineEventInfo::TitleChanged {
        tab,
        title: "B\u{202E}".into(),
    }));
    let snap = core.dispatch(BrowserCommand::GoBack { tab }).unwrap();
    assert_eq!(snap.tabs[0].title.as_deref(), Some("B"));
    assert!(
        engine
            .calls()
            .contains(&EngineCall::Back(pb_api::TabId(tab)))
    );
    assert_eq!(engine.privacy().map(|p| p.send_gpc), Some(true));
}

#[test]
fn core_errors_arrive_as_typed_codes() {
    let (_, _, core) = webkit();
    assert_eq!(
        core.dispatch(BrowserCommand::CloseTab { tab: 42 }).err(),
        Some(BrowserError::UnknownTab { id: 42 })
    );
    assert_eq!(
        core.submit_address_bar("javascript:alert(1)".into(), None, false)
            .err(),
        Some(BrowserError::DisallowedScheme)
    );
    assert_eq!(
        core.dispatch(BrowserCommand::ReopenClosedTab).err(),
        Some(BrowserError::NothingToReopen)
    );
    assert!(matches!(
        core.import_settings(b"nope".to_vec()),
        Err(BrowserError::InvalidData { .. })
    ));
}

#[test]
fn adapter_failures_become_engine_errors_and_change_nothing() {
    let engine = Arc::new(FakeEngine::with_failing_loads(caps(false)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(WebKitFake(Arc::new(SimulatedWebKitTarget::default()))),
        default_policy(),
    )
    .unwrap();
    let err = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://a.example/".into()),
            private: false,
        })
        .unwrap_err();
    assert!(matches!(err, BrowserError::Engine { .. }));
    assert!(core.snapshot().tabs.is_empty());
    assert!(engine.open_tabs().is_empty());
}

#[test]
fn webkit_rules_compile_off_the_ui_thread_and_install() {
    let (_, target, core) = webkit();
    assert_eq!(
        core.blocking_kind(),
        BlockingKind::Declarative {
            format: RuleFormatKind::WebKitContentRules
        }
    );
    let worker = core.clone();
    let rules = std::thread::spawn(move || worker.compile_rules(vec![FILTERS.into()]))
        .join()
        .unwrap()
        .unwrap();
    core.install_rules(rules.clone()).unwrap();
    assert!(target.would_block(
        "https://ads.example/x.js",
        "https://news.example/",
        "script"
    ));
    assert_eq!(
        core.install_rules(rules).err(),
        Some(BrowserError::RulesAlreadyUsed)
    );
    assert!(core.request_matcher().is_none());
}

#[test]
fn per_request_matchers_follow_site_shields() {
    let (_, core) = per_request();
    let matcher = core.request_matcher().unwrap();
    core.install_rules(core.compile_rules(vec![FILTERS.into()]).unwrap())
        .unwrap();
    let ad = || {
        matcher.should_block(
            "https://ads.example/x.js".into(),
            "https://news.example/a".into(),
            ResourceKind::Script,
        )
    };
    assert!(ad());
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://news.example/a".into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.set_site_shields(tab, false).unwrap();
    assert!(!ad());
    assert!(!core.shields_status(tab).unwrap().enabled);
}

#[test]
fn settings_and_sessions_round_trip_without_private_tabs() {
    let (_, _, core) = webkit();
    let mut policy = default_policy();
    policy.search_engine = SearchEngineKind::Mojeek;
    core.set_policy(policy).unwrap();
    core.dispatch(BrowserCommand::OpenTab {
        url: Some("https://a.example/".into()),
        private: false,
    })
    .unwrap();
    core.dispatch(BrowserCommand::OpenTab {
        url: Some("https://secret.example/".into()),
        private: true,
    })
    .unwrap();
    let settings = core.export_settings();
    let session = core.export_session();
    assert!(!String::from_utf8_lossy(&session).contains("secret"));

    let (engine, _, fresh) = webkit();
    assert!(!fresh.settings_weaken_privacy(settings.clone()).unwrap());
    assert_eq!(fresh.import_settings(settings).unwrap(), policy);
    assert_eq!(
        fresh.classify_address_bar("cats".into()).unwrap(),
        AddressKind::Search {
            url: "https://www.mojeek.com/search?q=cats".into()
        }
    );
    let snap = fresh.restore_session(session).unwrap();
    assert_eq!(snap.tabs.len(), 1);
    assert!(!snap.tabs[0].private);
    assert_eq!(engine.open_tabs().len(), 1);
}

#[test]
fn memory_pressure_reports_discarded_tabs() {
    let (_, _, core) = webkit();
    for url in ["https://a.example/", "https://b.example/"] {
        core.dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap();
    }
    assert_eq!(core.on_memory_pressure().unwrap(), 1);
    assert!(core.snapshot().tabs[0].discarded);
}

#[test]
fn snapshot_debug_output_hides_urls() {
    let (_, _, core) = webkit();
    core.dispatch(BrowserCommand::OpenTab {
        url: Some("https://secret.example/".into()),
        private: false,
    })
    .unwrap();
    let shown = format!("{:?}", core.snapshot());
    assert!(!shown.contains("secret"), "{shown}");
}
