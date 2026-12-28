//! The fakes are used throughout the core's tests, so they must honour the
//! same contracts as real adapters.

#![cfg(feature = "fakes")]

use pb_ports::fakes::{
    FakeEngine, FakePlatform, InMemorySecureStore, RecordingShieldsTarget, SimulatedWebKitTarget,
};
use pb_ports::{EngineCapabilities, RuleFormat, conformance};

#[test]
fn in_memory_secure_store_conforms() {
    conformance::secure_store(&InMemorySecureStore::default());
}

#[test]
fn fake_engine_without_private_sessions_conforms() {
    conformance::engine(&FakeEngine::default());
}

#[test]
fn fake_engine_with_private_sessions_conforms() {
    let caps = EngineCapabilities {
        private_sessions: true,
        ..EngineCapabilities::default()
    };
    conformance::engine(&FakeEngine::with_capabilities(caps));
}

#[test]
fn recording_shields_target_conforms() {
    conformance::shields_target(&RecordingShieldsTarget::new(vec![
        RuleFormat::WebKitContentRules,
    ]));
}

#[test]
fn simulated_webkit_target_conforms() {
    conformance::shields_target(&SimulatedWebKitTarget::default());
}

#[test]
fn fake_platform_conforms() {
    conformance::platform(&FakePlatform::new(1_000));
}

/// A broken platform whose "random" bytes alternate between two values.
struct CyclingPlatform(std::sync::atomic::AtomicU8);

impl pb_ports::PlatformPort for CyclingPlatform {
    fn data_dir(&self) -> std::path::PathBuf {
        std::path::PathBuf::new()
    }
    fn is_online(&self) -> bool {
        false
    }
    fn now_unix_ms(&self) -> u64 {
        0
    }
    fn fill_random(&self, buf: &mut [u8]) -> Result<(), pb_ports::PortError> {
        let n = self.0.fetch_xor(1, std::sync::atomic::Ordering::Relaxed);
        buf.fill(n + 1);
        Ok(())
    }
}

#[test]
#[should_panic(expected = "random draws must never repeat")]
fn regression_a_platform_whose_random_bytes_repeat_fails_conformance() {
    conformance::platform(&CyclingPlatform(std::sync::atomic::AtomicU8::new(0)));
}

#[test]
fn a_fake_engine_can_start_and_stop_failing_loads() {
    use pb_ports::EnginePort;
    let engine = pb_ports::fakes::FakeEngine::default();
    let tab = pb_ports::TabId(1);
    engine.open_tab(tab, false).unwrap();
    engine.set_failing_loads(true);
    assert!(engine.load_url(tab, "https://a.test/").is_err());
    engine.set_failing_loads(false);
    assert!(engine.load_url(tab, "https://a.test/").is_ok());
}

#[test]
fn the_fake_engine_records_and_can_fail_site_clears() {
    use pb_ports::EnginePort;
    use pb_ports::fakes::EngineCall;
    let engine = FakeEngine::default();
    engine.clear_site_data("a.example").unwrap();
    assert_eq!(
        engine.calls(),
        [EngineCall::ClearSiteData("a.example".into())]
    );
    let failing = FakeEngine::with_failing_clears(EngineCapabilities::default());
    assert!(failing.clear_site_data("a.example").is_err());
}

#[test]
fn the_fake_engine_records_find_steps_and_rejects_unknown_tabs() {
    use pb_ports::fakes::EngineCall;
    use pb_ports::{EnginePort, FindRequest, PortError, TabId};
    let engine = FakeEngine::default();
    assert!(matches!(
        engine.find(TabId(1), &FindRequest::Next),
        Err(PortError::UnknownTab(1))
    ));
    engine.open_tab(TabId(1), false).unwrap();
    engine
        .find(TabId(1), &FindRequest::Start("a".into()))
        .unwrap();
    engine.find(TabId(1), &FindRequest::Stop).unwrap();
    assert!(engine.calls().ends_with(&[
        EngineCall::Find(TabId(1), FindRequest::Start("a".into())),
        EngineCall::Find(TabId(1), FindRequest::Stop),
    ]));
    assert!(!format!("{:?}", FindRequest::Start("secret".into())).contains("secret"));
}

#[test]
fn fake_engines_with_and_without_page_zoom_conform() {
    use pb_ports::{EnginePort, PortError, TabId};
    conformance::engine(&FakeEngine::default());
    let engine = FakeEngine::default();
    engine.open_tab(TabId(1), false).unwrap();
    engine.set_zoom(TabId(1), 125).unwrap();
    assert_eq!(engine.tab(TabId(1)).unwrap().zoom, Some(125));
    let no_zoom = FakeEngine::without_page_zoom(EngineCapabilities::default());
    conformance::engine(&no_zoom);
    no_zoom.open_tab(TabId(1), false).unwrap();
    assert!(matches!(
        no_zoom.set_zoom(TabId(1), 125),
        Err(PortError::Unsupported)
    ));
}

#[test]
fn the_fake_engine_records_muting_only_with_the_capability() {
    use pb_ports::fakes::EngineCall;
    use pb_ports::{EnginePort, PortError, TabId};
    let without = FakeEngine::default();
    without.open_tab(TabId(1), false).unwrap();
    assert!(matches!(
        without.set_muted(TabId(1), true),
        Err(PortError::Unsupported)
    ));
    let engine = FakeEngine::with_capabilities(EngineCapabilities {
        tab_audio: true,
        ..EngineCapabilities::default()
    });
    conformance::engine(&engine);
    engine.open_tab(TabId(1), false).unwrap();
    engine.set_muted(TabId(1), true).unwrap();
    assert!(engine.tab(TabId(1)).unwrap().muted);
    assert!(
        engine
            .calls()
            .ends_with(&[EngineCall::SetMuted(TabId(1), true)])
    );
}

#[test]
fn the_fake_engine_records_desktop_mode() {
    use pb_ports::fakes::EngineCall;
    use pb_ports::{EnginePort, TabId};
    let engine = FakeEngine::default();
    engine.open_tab(TabId(1), false).unwrap();
    engine.set_desktop_mode(TabId(1), true).unwrap();
    assert!(engine.tab(TabId(1)).unwrap().desktop);
    assert!(
        engine
            .calls()
            .ends_with(&[EngineCall::SetDesktopMode(TabId(1), true)])
    );
}
