//! History, bookmarks and Burn through the bindings, with Rust stand-ins
//! for the Swift/Kotlin secure-store and platform adapters.

#![allow(clippy::unwrap_used)]

mod support;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pb_ffi::{
    AdapterError, BreakageKindInfo, BrowserCommand, BrowserCore, BrowserData, BrowserError,
    EngineEventInfo, HistoryRangeKind, HistoryRetentionKind, PlatformAdapter, SecureStoreAdapter,
    default_policy,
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

/// Deterministic "random" bytes; `short` answers one byte too few.
struct Device {
    counter: AtomicU64,
    short: bool,
    now: AtomicU64,
}

impl Device {
    fn new(short: bool) -> Self {
        Self {
            counter: AtomicU64::new(1),
            short,
            now: AtomicU64::new(1_700_000_000_000),
        }
    }
}

impl PlatformAdapter for Device {
    fn data_dir(&self) -> String {
        String::new()
    }
    fn is_online(&self) -> bool {
        false
    }
    fn now_unix_ms(&self) -> u64 {
        self.now.load(Ordering::Relaxed)
    }
    fn random_bytes(&self, len: u32) -> Result<Vec<u8>, AdapterError> {
        let len = len as usize - usize::from(self.short);
        Ok((0..len)
            .map(|_| {
                let n = self.counter.fetch_add(0x9E37_79B9, Ordering::Relaxed);
                (n ^ (n >> 7)) as u8
            })
            .collect())
    }
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pb-ffi-{}-{name}.db", std::process::id()));
        let db = Self(path);
        db.cleanup();
        db
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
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

fn core() -> (Arc<FakeEngine>, Arc<BrowserCore>) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    (engine, core)
}

fn open(core: &BrowserCore, url: &str, private: bool) -> u64 {
    let snap = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap();
    snap.active.unwrap()
}

#[test]
fn a_shell_moves_visits_from_the_core_into_encrypted_storage() {
    let db = TempDb::new("flow");
    let (_, core) = core();
    let data = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    data.warm_up().unwrap();

    let tab = open(&core, "https://garden.test/roses", false);
    core.handle_engine_event(EngineEventInfo::TitleChanged {
        tab,
        title: "Rose care".into(),
    });
    core.handle_engine_event(EngineEventInfo::LoadFinished { tab });
    let private = open(&core, "https://private.test/", true);
    core.handle_engine_event(EngineEventInfo::LoadFinished { tab: private });

    data.record(core.take_history_updates()).unwrap();
    let history = data.history(10, 0).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].url, "https://garden.test/roses");
    assert_eq!(history[0].title.as_deref(), Some("Rose care"));
    data.compact().unwrap();
    assert_eq!(data.history(10, 0).unwrap(), history);

    data.add_bookmark("https://garden.test/roses".into(), None)
        .unwrap();
    let found = data.suggest("rose".into(), 5).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].bookmarked);
    assert!(data.suggest("private".into(), 5).unwrap().is_empty());
}

#[test]
fn burn_through_the_bindings_clears_website_data_and_tabs() {
    let db = TempDb::new("burn");
    let (engine, core) = core();
    let data = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    let tab = open(&core, "https://a.test/", false);
    core.handle_engine_event(EngineEventInfo::LoadFinished { tab });
    data.record(core.take_history_updates()).unwrap();

    let snap = core.dispatch(BrowserCommand::Burn).unwrap();
    data.clear_history().unwrap();
    assert!(snap.tabs.is_empty());
    assert!(!snap.can_reopen_closed_tab);
    assert!(engine.calls().contains(&EngineCall::ClearWebsiteData));
    assert!(data.history(10, 0).unwrap().is_empty());
}

#[test]
fn a_shell_clears_recent_history_and_expires_old_history() {
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let db = TempDb::new("retention");
    let device = Arc::new(Device::new(false));
    let (_, core) = core();
    let data = BrowserData::open(db.path(), Arc::new(Keychain::default()), device.clone()).unwrap();
    let visit = |url: &str| {
        let tab = open(&core, url, false);
        core.handle_engine_event(EngineEventInfo::LoadFinished { tab });
        data.record(core.take_history_updates()).unwrap();
    };
    visit("https://old.test/");
    device.now.fetch_add(40 * DAY, Ordering::Relaxed);
    visit("https://week.test/");
    device.now.fetch_add(3 * DAY, Ordering::Relaxed);
    visit("https://now.test/");

    assert_eq!(
        data.clear_history_range(HistoryRangeKind::LastHour)
            .unwrap(),
        1
    );
    // The default keeps 90 days: nothing to expire yet.
    let launch = core.on_launch(None, false).unwrap();
    let max_age = launch.expire_history_older_than_ms.unwrap();
    assert_eq!(data.expire_history(max_age).unwrap(), 0);
    // The user shortens retention to a month: the 43-day-old page goes.
    let mut policy = default_policy();
    policy.history_retention = HistoryRetentionKind::OneMonth;
    assert!(core.policy_shortens_history(policy));
    core.set_policy(policy).unwrap();
    assert!(!core.policy_shortens_history(policy));
    assert_eq!(core.history_max_age_ms(), Some(30 * DAY));
    assert_eq!(data.expire_history(30 * DAY).unwrap(), 1);
    let left: Vec<_> = data
        .history(10, 0)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect();
    assert_eq!(left, ["https://week.test/"]);
}

#[test]
fn the_store_reopens_with_the_key_from_the_secure_store() {
    let db = TempDb::new("reopen");
    let keychain = Arc::new(Keychain::default());
    {
        let data =
            BrowserData::open(db.path(), keychain.clone(), Arc::new(Device::new(false))).unwrap();
        data.add_bookmark("https://kept.test/".into(), Some("Kept".into()))
            .unwrap();
    }
    assert_eq!(
        keychain.0.lock().unwrap().len(),
        1,
        "one key, stored in the keychain"
    );
    let data = BrowserData::open(db.path(), keychain, Arc::new(Device::new(false))).unwrap();
    assert!(data.is_bookmarked("https://kept.test/".into()).unwrap());
    assert!(data.remove_bookmark("https://kept.test/".into()).unwrap());
}

#[test]
fn a_platform_that_returns_too_few_random_bytes_is_refused() {
    let db = TempDb::new("short");
    let err = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(true)),
    )
    .err()
    .unwrap();
    assert!(matches!(err, BrowserError::Storage { .. }), "{err:?}");
}

#[test]
fn storage_errors_carry_no_user_data() {
    let db = TempDb::new("errors");
    let data = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    let long = format!("https://secret.test/{}", "a".repeat(70_000));
    let err = data.add_bookmark(long, None).unwrap_err();
    assert_eq!(err, BrowserError::TooLongToStore);
    assert!(!format!("{err:?} {err}").contains("secret"));
}

#[test]
fn erasing_all_data_removes_the_key_and_closes_the_store() {
    let db = TempDb::new("erase");
    let keychain = Arc::new(Keychain::default());
    let data =
        BrowserData::open(db.path(), keychain.clone(), Arc::new(Device::new(false))).unwrap();
    data.add_bookmark("https://a.test/".into(), None).unwrap();
    data.erase().unwrap();
    assert!(keychain.0.lock().unwrap().is_empty());
    assert!(!db.0.exists());
    assert!(matches!(
        data.bookmarks(),
        Err(BrowserError::Storage { .. })
    ));
    data.erase().unwrap();
}

/// A keychain whose first delete fails, as when the device is locked.
#[derive(Default)]
struct LockedOnce {
    inner: Keychain,
    failed: std::sync::atomic::AtomicBool,
}

impl SecureStoreAdapter for LockedOnce {
    fn get(&self, name: String) -> Result<Option<Vec<u8>>, AdapterError> {
        self.inner.get(name)
    }
    fn put(&self, name: String, value: Vec<u8>) -> Result<(), AdapterError> {
        self.inner.put(name, value)
    }
    fn delete(&self, name: String) -> Result<(), AdapterError> {
        if !self.failed.swap(true, Ordering::SeqCst) {
            return Err(AdapterError::Platform {
                reason: "locked".into(),
            });
        }
        self.inner.delete(name)
    }
}

#[test]
fn regression_a_failed_erase_can_be_retried_until_nothing_is_left() {
    let db = TempDb::new("retry");
    let keychain = Arc::new(LockedOnce::default());
    let data =
        BrowserData::open(db.path(), keychain.clone(), Arc::new(Device::new(false))).unwrap();
    data.add_bookmark("https://a.test/".into(), None).unwrap();
    assert!(data.erase().is_err(), "the first attempt fails");
    assert!(db.0.exists(), "nothing deleted without the key gone first");
    data.erase().unwrap();
    assert!(keychain.inner.0.lock().unwrap().is_empty());
    assert!(!db.0.exists());
}

#[test]
fn suggestions_never_wait_and_are_empty_until_warmed_up() {
    let db = TempDb::new("cold");
    let data = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    data.add_bookmark("https://a.test/".into(), Some("Apple".into()))
        .unwrap();
    assert!(data.suggest("apple".into(), u32::MAX).unwrap().is_empty());
    data.warm_up().unwrap();
    assert_eq!(data.suggest("apple".into(), u32::MAX).unwrap().len(), 1);
}

#[test]
fn clear_on_exit_through_the_bindings() {
    let (engine, core) = core();
    let mut policy = default_policy();
    policy.clear_on_exit = true;
    core.set_policy(policy).unwrap();
    open(&core, "https://a.test/", false);
    let plan = core.on_exit();
    assert!(plan.clear_history && !plan.save_session && plan.website_data_cleared);
    assert!(
        plan.save_settings,
        "the settings file must drop forgotten permissions"
    );
    assert!(engine.calls().contains(&EngineCall::ClearWebsiteData));
    let launch = core.on_launch(Some(b"{}".to_vec()), false).unwrap();
    assert!(launch.clear_history && launch.save_settings);
    assert!(launch.snapshot.tabs.is_empty());
}

#[test]
fn fingerprinting_through_the_bindings() {
    let (_, core) = core();
    let t = open(&core, "https://a.example/", false);
    assert_eq!(
        core.fingerprint_plan(t, "https://a.example/".into()),
        Err(BrowserError::FingerprintingNotStarted)
    );
    // Too few random bytes from the platform: refused, still not started.
    assert!(
        core.start_fingerprinting(Arc::new(Device::new(true)))
            .is_err()
    );
    core.start_fingerprinting(Arc::new(Device::new(false)))
        .unwrap();
    let plan = core
        .fingerprint_plan(t, "https://a.example/x".into())
        .unwrap()
        .unwrap();
    assert_eq!(plan.seed.len(), 32);
    assert!(!format!("{plan:?}").contains("seed"));
    assert!(
        core.fingerprint_plan(t, "about:blank".into())
            .unwrap()
            .is_none()
    );
}

#[test]
fn breakage_reports_through_the_bindings() {
    let (_, core) = core();
    let t = open(&core, "https://www.a.example/path?q=secret", false);
    let r = core
        .breakage_report(t, BreakageKindInfo::Media, "2.1.0".into())
        .unwrap();
    assert_eq!(r.site, "a.example");
    let body = String::from_utf8(r.body).unwrap();
    assert!(body.contains("\"kind\":\"media\""));
    assert!(!body.contains("secret"));
    let p = open(&core, "https://a.example/", true);
    assert_eq!(
        core.breakage_report(p, BreakageKindInfo::Other, "2.1.0".into()),
        Err(BrowserError::PrivateTab)
    );
}

#[test]
fn a_shell_files_bookmarks_in_folders_and_moves_them_between_browsers() {
    let db = TempDb::new("folders");
    let data = BrowserData::open(
        db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    let work = data.create_folder("Work".into(), None).unwrap();
    let docs = data.create_folder("Docs".into(), Some(work)).unwrap();
    data.add_bookmark_in("https://wiki.test/".into(), Some("Wiki".into()), Some(docs))
        .unwrap();
    data.add_bookmark("https://top.test/".into(), None).unwrap();
    assert_eq!(data.bookmark_count().unwrap(), 2);
    let inside = data.bookmarks_in(Some(docs), 10, 0).unwrap();
    assert_eq!(inside[0].folder, Some(docs));
    assert!(
        data.move_bookmark("https://top.test/".into(), Some(work))
            .unwrap()
    );
    assert!(
        data.update_bookmark(
            "https://wiki.test/".into(),
            "https://wiki2.test/".into(),
            Some("Wiki 2".into())
        )
        .unwrap()
    );
    assert_eq!(
        data.move_folder(work, Some(docs)).unwrap_err(),
        BrowserError::FolderCycle
    );
    assert_eq!(
        data.update_bookmark(
            "https://wiki2.test/".into(),
            "https://top.test/".into(),
            None
        )
        .unwrap_err(),
        BrowserError::AlreadyBookmarked
    );
    assert!(data.rename_folder(docs, "Documents".into()).unwrap());
    let html = data.export_bookmarks_html().unwrap();
    assert!(html.contains("Documents") && html.contains("https://wiki2.test/"));
    assert!(data.remove_folder(work).unwrap());
    assert_eq!(
        data.bookmarks_in(Some(work), 10, 0).unwrap_err(),
        BrowserError::FolderNotFound
    );
    let folders = data.folders().unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].parent, None, "Docs moved up to the top level");
    // The exported file brings everything into a fresh store.
    let other_db = TempDb::new("folders-import");
    let other = BrowserData::open(
        other_db.path(),
        Arc::new(Keychain::default()),
        Arc::new(Device::new(false)),
    )
    .unwrap();
    let summary = other.import_bookmarks_html(html, None).unwrap();
    assert_eq!((summary.bookmarks, summary.folders), (2, 2));
    assert_eq!(
        other
            .import_bookmarks_html("x".repeat(pb_api::MAX_IMPORT_BYTES + 1), None)
            .unwrap_err(),
        BrowserError::FileTooLarge
    );
}
