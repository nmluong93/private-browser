//! Encrypted session and settings files through the bindings.

#![allow(clippy::unwrap_used)]

mod support;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pb_ffi::{
    AdapterError, BrowserCommand, BrowserCore, BrowserError, FileSealer, PlatformAdapter,
    SealedFileKind, SecureStoreAdapter, default_policy, is_sealed_file,
};
use pb_ports::fakes::FakeEngine;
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
            .map(|_| {
                let n = self.0.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
                let z = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                (z ^ (z >> 31)) as u8
            })
            .collect())
    }
}

fn sealer(keychain: &Arc<Keychain>, seed: u64) -> Arc<FileSealer> {
    FileSealer::open(keychain.clone(), Arc::new(Device(AtomicU64::new(seed)))).unwrap()
}

fn new_core() -> Arc<BrowserCore> {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    BrowserCore::new(
        Arc::new(EngineFake(engine)),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap()
}

#[test]
fn a_shell_saves_and_restores_an_encrypted_session() {
    let keychain = Arc::new(Keychain::default());
    let core = new_core();
    core.dispatch(BrowserCommand::OpenTab {
        url: Some("https://secret.example/inbox".into()),
        private: false,
    })
    .unwrap();
    let file = sealer(&keychain, 1)
        .seal(SealedFileKind::Session, core.export_session())
        .unwrap();
    assert!(is_sealed_file(file.clone()));
    assert!(!String::from_utf8_lossy(&file).contains("secret"));

    // Next launch: a new sealer finds the same key.
    let plain = sealer(&keychain, 2)
        .unseal(SealedFileKind::Session, file)
        .unwrap();
    let restored = new_core().restore_session(plain).unwrap();
    assert_eq!(restored.tabs.len(), 1);
}

#[test]
fn settings_cannot_be_read_back_as_a_session() {
    let keychain = Arc::new(Keychain::default());
    let s = sealer(&keychain, 1);
    let file = s
        .seal(SealedFileKind::Settings, new_core().export_settings())
        .unwrap();
    assert!(matches!(
        s.unseal(SealedFileKind::Session, file),
        Err(BrowserError::Storage { .. })
    ));
}

#[test]
fn files_sealed_before_the_key_was_erased_stay_unreadable() {
    let keychain = Arc::new(Keychain::default());
    let file = sealer(&keychain, 1)
        .seal(SealedFileKind::Session, b"tabs".to_vec())
        .unwrap();
    keychain.0.lock().unwrap().clear();
    assert!(
        sealer(&keychain, 0xDEAD_BEEF)
            .unseal(SealedFileKind::Session, file)
            .is_err()
    );
    assert!(!is_sealed_file(b"{\"version\":1}".to_vec()));
}
