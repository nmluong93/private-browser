//! The bindings' Rust side, driven as a shell would drive it: foreign
//! adapters in, records and errors out.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{
    AddressKind, BlockingKind, BrowserCommand, BrowserCore, BrowserError, EngineEventInfo,
    ErrorActionKind, ErrorPageInfo, LoadErrorKind, ResourceKind, RuleFormatKind, SearchEngineKind,
    default_policy,
};
use pb_ports::fakes::{EngineCall, FakeEngine, SimulatedGeckoTarget, SimulatedWebKitTarget};
use support::{EngineFake, GeckoFake, PerRequestFake, WebKitFake, caps};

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

/// A list of dangerous sites with only `phishing.test` on it.
const PHISHING_LIST: &[u8] = b"PBSITES1\x8c\x0d\xa6\x07\x6b\x80\x2d\x89";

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
    assert!(
        core.cosmetic_matcher().is_none(),
        "WebKit compiles hiding rules in"
    );
}

#[test]
fn webkit_hiding_rules_and_site_exceptions_reach_the_adapter() {
    let (_, target, core) = webkit();
    let install = |filters: String| {
        core.install_rules(core.compile_rules(vec![filters]).unwrap())
            .unwrap();
        target.rule_count()
    };
    let network_only = install(FILTERS.into());
    let with_hiding = install(format!("{FILTERS}##.banner\n"));
    assert!(with_hiding > network_only, "hiding rules are installed too");
    let news = "https://news.example/";
    assert!(target.would_block("https://ads.example/x.js", news, "script"));

    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(news.into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.set_site_shields(tab, false).unwrap();
    assert!(!target.would_block("https://ads.example/x.js", news, "script"));
}

#[test]
fn gecko_rules_compile_install_and_follow_site_shields() {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(false)));
    let target = Arc::new(SimulatedGeckoTarget::default());
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine)),
        Arc::new(GeckoFake(target.clone())),
        default_policy(),
    )
    .unwrap();
    assert_eq!(
        core.blocking_kind(),
        BlockingKind::Declarative {
            format: RuleFormatKind::GeckoExtension
        }
    );
    let worker = core.clone();
    let rules = std::thread::spawn(move || worker.compile_rules(vec![FILTERS.into()]))
        .join()
        .unwrap()
        .unwrap();
    core.install_rules(rules).unwrap();
    let (ad, page) = ("https://ads.example/x.js", "https://news.example/");
    assert!(target.would_block(ad, page, "script"));
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(page.into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.set_site_shields(tab, false).unwrap();
    assert!(!target.would_block(ad, page, "script"), "shields off here");
    assert!(target.would_block(ad, "https://other.example/", "script"));
    // News framed by another site keeps its shields on there.
    let other = "https://other.example/";
    assert!(target.would_block_in_frame(ad, other, Some(page), "script"));
    assert!(core.request_matcher().is_none());
    let cosmetics = core
        .cosmetic_matcher()
        .expect("Gecko gets hiding from the core");
    assert!(!cosmetics.should_block(
        ad.into(),
        "https://other.example/".into(),
        ResourceKind::Script
    ));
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

/// An engine that reports events synchronously from inside `load_url`,
/// as WebKit and GeckoView delegates often do.
struct ReentrantEngine {
    inner: EngineFake,
    core: std::sync::OnceLock<std::sync::Weak<BrowserCore>>,
}

impl pb_ffi::EngineAdapter for ReentrantEngine {
    fn capabilities(&self) -> pb_ffi::EngineCapabilitiesInfo {
        self.inner.capabilities()
    }
    fn open_tab(&self, id: u64, private: bool) -> Result<(), pb_ffi::AdapterError> {
        self.inner.open_tab(id, private)
    }
    fn close_tab(&self, id: u64) -> Result<(), pb_ffi::AdapterError> {
        self.inner.close_tab(id)
    }
    fn load_url(&self, id: u64, url: String) -> Result<(), pb_ffi::AdapterError> {
        self.inner.load_url(id, url)?;
        if let Some(core) = self.core.get().and_then(std::sync::Weak::upgrade) {
            assert!(core.handle_engine_event(EngineEventInfo::TitleChanged {
                tab: id,
                title: "Reported while busy".into(),
            }));
        }
        Ok(())
    }
    fn go_back(&self, id: u64) -> Result<(), pb_ffi::AdapterError> {
        self.inner.go_back(id)
    }
    fn go_forward(&self, id: u64) -> Result<(), pb_ffi::AdapterError> {
        self.inner.go_forward(id)
    }
    fn reload(&self, id: u64) -> Result<(), pb_ffi::AdapterError> {
        self.inner.reload(id)
    }
    fn stop(&self, id: u64) -> Result<(), pb_ffi::AdapterError> {
        self.inner.stop(id)
    }
    fn apply_privacy(&self, s: pb_ffi::EnginePrivacyInfo) -> Result<(), pb_ffi::AdapterError> {
        self.inner.apply_privacy(s)
    }
    fn clear_website_data(&self) -> Result<(), pb_ffi::AdapterError> {
        self.inner.clear_website_data()
    }
    fn clear_site_data(&self, site: String) -> Result<(), pb_ffi::AdapterError> {
        self.inner.clear_site_data(site)
    }
    fn find(&self, id: u64, request: pb_ffi::FindRequestInfo) -> Result<(), pb_ffi::AdapterError> {
        self.inner.find(id, request)
    }
    fn set_zoom(&self, id: u64, percent: u16) -> Result<(), pb_ffi::AdapterError> {
        self.inner.set_zoom(id, percent)
    }
    fn set_muted(&self, id: u64, muted: bool) -> Result<(), pb_ffi::AdapterError> {
        self.inner.set_muted(id, muted)
    }
    fn set_desktop_mode(&self, id: u64, desktop: bool) -> Result<(), pb_ffi::AdapterError> {
        self.inner.set_desktop_mode(id, desktop)
    }
}

#[test]
fn regression_events_reported_from_inside_an_adapter_call_do_not_deadlock() {
    let engine = Arc::new(ReentrantEngine {
        inner: EngineFake(Arc::new(FakeEngine::with_capabilities(caps(false)))),
        core: std::sync::OnceLock::new(),
    });
    let core = BrowserCore::new(
        engine.clone(),
        Arc::new(WebKitFake(Arc::new(SimulatedWebKitTarget::default()))),
        default_policy(),
    )
    .unwrap();
    engine.core.set(Arc::downgrade(&core)).ok().unwrap();
    let snap = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://a.example/".into()),
            private: false,
        })
        .unwrap();
    // The event was queued during the call and applied before it returned.
    assert_eq!(
        core.snapshot().tabs[0].title.as_deref(),
        Some("Reported while busy")
    );
    assert_eq!(snap.tabs.len(), 1);
}

#[test]
fn oversized_filter_lists_are_an_error_not_a_crash() {
    let (_, _, core) = webkit();
    let huge = "x".repeat(pb_api::MAX_LIST_BYTES + 1);
    assert!(matches!(
        core.compile_rules(vec![huge]),
        Err(BrowserError::Shields { .. })
    ));
}

#[test]
fn a_shell_shows_load_errors_and_can_continue_over_http() {
    let (engine, core) = per_request();
    let snap = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("http://old.example/".into()),
            private: false,
        })
        .unwrap();
    let tab = snap.active.unwrap();
    assert!(core.handle_engine_event(EngineEventInfo::LoadFailed {
        tab,
        error: LoadErrorKind::TimedOut,
    }));
    assert_eq!(
        core.snapshot().tabs[0].load_error,
        Some(LoadErrorKind::HttpsUnavailable)
    );
    assert_eq!(
        core.error_page(tab),
        Some(ErrorPageInfo {
            error: LoadErrorKind::HttpsUnavailable,
            primary: ErrorActionKind::CloseTab,
            secondary: Some(ErrorActionKind::ContinueOverHttp),
        })
    );
    let snap = core.continue_over_http(tab).unwrap();
    assert_eq!(snap.tabs[0].url.as_deref(), Some("http://old.example/"));
    assert_eq!(snap.tabs[0].load_error, None);
    assert!(engine.calls().contains(&EngineCall::Load(
        pb_api::TabId(tab),
        "http://old.example/".into()
    )));
    assert_eq!(
        core.continue_over_http(tab).unwrap_err(),
        BrowserError::NoHttpFallback
    );
}

#[test]
fn a_shell_warns_about_a_dangerous_site_and_can_open_it_anyway() {
    let (engine, core) = per_request();
    let guard = core.site_guard();
    let url = "https://phishing.test/";
    assert!(!guard.refuses(url.into(), false), "no list yet");
    assert!(matches!(
        guard.load(b"not a list".to_vec()),
        Err(BrowserError::Shields { .. })
    ));
    guard.load(PHISHING_LIST.to_vec()).unwrap();
    assert!(guard.refuses(url.into(), false));
    let snap = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap();
    let tab = snap.active.unwrap();
    core.handle_engine_event(EngineEventInfo::LoadFailed {
        tab,
        error: LoadErrorKind::DangerousSite,
    });
    assert_eq!(
        core.error_page(tab),
        Some(ErrorPageInfo {
            error: LoadErrorKind::DangerousSite,
            primary: ErrorActionKind::CloseTab,
            secondary: Some(ErrorActionKind::OpenDangerousSite),
        })
    );
    let before = engine.calls().len();
    core.open_dangerous_site(tab).unwrap();
    assert!(engine.calls().len() > before);
    assert!(!guard.refuses(url.into(), false));
    assert_eq!(
        core.open_dangerous_site(tab).unwrap_err(),
        BrowserError::NoSiteWarning
    );
}

#[test]
fn tabs_can_be_pinned_moved_duplicated_and_closed_in_batches() {
    let (_, core) = per_request();
    let open = |url: &str| {
        core.dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap()
    };
    let a = open("https://a.example/");
    let b = open("https://b.example/");
    let snap = core
        .dispatch(BrowserCommand::SetTabPinned {
            tab: b,
            pinned: true,
        })
        .unwrap();
    assert!(snap.tabs[0].pinned);
    assert_eq!(snap.tabs[0].id, b);
    let snap = core
        .dispatch(BrowserCommand::MoveTab { tab: a, to: 0 })
        .unwrap();
    assert_eq!(snap.tabs[1].id, a, "unpinned tabs stay after pinned ones");
    let snap = core
        .dispatch(BrowserCommand::DuplicateTab { tab: a })
        .unwrap();
    assert_eq!(snap.tabs.len(), 3);
    let snap = core
        .dispatch(BrowserCommand::CloseOtherTabs { tab: a })
        .unwrap();
    assert_eq!(snap.tabs.len(), 2, "the pinned tab stays");
    assert!(snap.can_reopen_closed_tab);
    let snap = core
        .dispatch(BrowserCommand::CloseTabsToRight { tab: b })
        .unwrap();
    assert_eq!(snap.tabs.len(), 1);
}
