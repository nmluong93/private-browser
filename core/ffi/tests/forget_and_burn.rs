//! The crash-safe Burn sequence and "Forget this site" through the
//! bindings, as a shell runs them (ADR 0020).

#![allow(clippy::unwrap_used)]

mod support;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pb_ffi::{
    AdapterError, BrowserCommand, BrowserCore, BrowserData, EngineEventInfo, PlatformAdapter,
    SecureStoreAdapter, default_policy, registrable_domain,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{EngineFake, PerRequestFake, caps};

#[derive(Default)]
struct Keychain(Mutex<HashMap<String, Vec<u8>>>);

impl SecureStoreAdapter for Keychain {
    fn get(&self, name: String) -> Result<Option<Vec<u8>>, AdapterError> {
        Ok(self.0.lock().unwrap().get(&name).cloned())
    }
    fn put(&self, name: String, value: Vec<u8>) -> Result<(), AdapterError> {
        self.0.lock().unwrap().insert(name, value);
        Ok(())
    }
    fn delete(&self, name: String) -> Result<(), AdapterError> {
        self.0.lock().unwrap().remove(&name);
        Ok(())
    }
}

/// Deterministic "random" bytes and a fixed clock.
struct Device(AtomicU64);

impl PlatformAdapter for Device {
    fn data_dir(&self) -> String {
        String::new()
    }
    fn is_online(&self) -> bool {
        false
    }
    fn now_unix_ms(&self) -> u64 {
        1_700_000_000_000
    }
    fn random_bytes(&self, len: u32) -> Result<Vec<u8>, AdapterError> {
        Ok((0..len)
            .map(|_| (self.0.fetch_add(0x9E37_79B9, Ordering::Relaxed) >> 3) as u8)
            .collect())
    }
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pb-ffi-forget-{}-{name}.db", std::process::id()));
        let db = Self(path);
        db.cleanup();
        db
    }
    fn cleanup(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = self.0.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn new_core() -> (Arc<FakeEngine>, Arc<BrowserCore>) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    (engine, core)
}

fn data(db: &TempDb, keys: &Arc<Keychain>) -> Arc<BrowserData> {
    BrowserData::open(
        db.0.to_string_lossy().into_owned(),
        keys.clone(),
        Arc::new(Device(AtomicU64::new(1))),
    )
    .unwrap()
}

fn visit(core: &BrowserCore, url: &str) {
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.handle_engine_event(EngineEventInfo::LoadFinished { tab });
}

#[test]
fn a_burn_cut_short_is_finished_at_the_next_launch() {
    let db = TempDb::new("burn");
    let keys = Arc::new(Keychain::default());
    let (_, core) = new_core();
    let store = data(&db, &keys);
    visit(&core, "https://secret.example/");
    store.record(core.take_history_updates()).unwrap();
    let session = core.export_session();

    // The shell starts a Burn, then the app is killed before history is
    // cleared and the session file is deleted.
    store.begin_burn().unwrap();
    core.dispatch(BrowserCommand::Burn).unwrap();
    drop(store);

    // Next launch.
    let (engine, core) = new_core();
    let store = data(&db, &keys);
    let pending = store.burn_pending().unwrap();
    assert!(pending);
    let launch = core.on_launch(Some(session), pending).unwrap();
    assert!(launch.snapshot.tabs.is_empty());
    assert!(launch.clear_history && launch.finish_burn);
    assert!(engine.calls().contains(&EngineCall::ClearWebsiteData));
    store.clear_history().unwrap();
    store.finish_burn().unwrap();
    assert!(store.history(10, 0).unwrap().is_empty());
    assert!(!store.burn_pending().unwrap());
}

#[test]
fn forgetting_a_site_through_the_bindings() {
    let db = TempDb::new("forget");
    let keys = Arc::new(Keychain::default());
    let (engine, core) = new_core();
    let store = data(&db, &keys);
    visit(&core, "https://news.example/a");
    visit(&core, "https://keep.example/");
    store.record(core.take_history_updates()).unwrap();
    let plan = core
        .forget_site("https://www.news.example/b".into())
        .unwrap();
    assert_eq!(plan.site, "news.example");
    assert!(
        !format!("{plan:?}").contains("news"),
        "Debug hides the site"
    );
    assert_eq!(store.forget_site(plan.site).unwrap(), 1);
    let left: Vec<String> = store
        .history(10, 0)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect();
    assert_eq!(left, ["https://keep.example/"]);
    assert!(
        engine
            .calls()
            .contains(&EngineCall::ClearSiteData("news.example".into()))
    );
    assert!(core.forget_site("about:blank".into()).is_err());
}

#[test]
fn a_shell_can_widen_a_site_to_its_registrable_domain() {
    assert_eq!(registrable_domain("m.shop.co.uk".into()), "shop.co.uk");
}
