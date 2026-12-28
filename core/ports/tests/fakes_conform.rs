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
