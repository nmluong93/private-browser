//! Conformance suites that every port adapter must pass.
//!
//! Each function panics with a descriptive message on the first contract
//! violation, so it can be called from any test harness (Rust tests here,
//! XCTest / JUnit through the FFI later). Enabled with the `fakes` feature.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use crate::{
    EnginePort, PlatformPort, PortError, RuleFormat, RulePayload, SecureStore, ShieldsTarget, TabId,
};

/// Check the [`SecureStore`] contract. `store` must start empty.
pub fn secure_store(store: &dyn SecureStore) {
    assert_eq!(store.get("k").unwrap(), None, "missing key must be None");
    store.put("k", b"one").unwrap();
    assert_eq!(store.get("k").unwrap().as_deref(), Some(&b"one"[..]));
    store.put("k", b"two").unwrap();
    assert_eq!(
        store.get("k").unwrap().as_deref(),
        Some(&b"two"[..]),
        "put must overwrite"
    );
    store.delete("k").unwrap();
    assert_eq!(store.get("k").unwrap(), None, "delete must remove");
    store
        .delete("k")
        .expect("deleting a missing key must succeed");
}

/// Check the [`PlatformPort`] contract.
pub fn platform(platform: &dyn PlatformPort) {
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    platform
        .fill_random(&mut a)
        .expect("fill_random must succeed");
    platform
        .fill_random(&mut b)
        .expect("fill_random must succeed");
    assert_ne!(a, [0u8; 32], "random bytes must not be all zero");
    assert_ne!(a, b, "two random draws must differ");
    // Nonces are drawn 24 bytes at a time; a generator that cycles or
    // repeats would reuse them (XChaCha20-Poly1305 then leaks plaintext).
    let mut seen = std::collections::HashSet::new();
    for _ in 0..64 {
        let mut nonce = [0u8; 24];
        platform
            .fill_random(&mut nonce)
            .expect("fill_random must succeed");
        assert!(seen.insert(nonce), "random draws must never repeat");
    }
    let mut odd = [0u8; 13];
    platform
        .fill_random(&mut odd)
        .expect("fill_random must fill buffers of any length");
    let t1 = platform.now_unix_ms();
    let t2 = platform.now_unix_ms();
    assert!(t2 >= t1, "time must not go backwards");
}

/// Check the [`EnginePort`] contract. `engine` must have no open tabs.
pub fn engine(engine: &dyn EnginePort) {
    let caps = engine.capabilities();
    assert_eq!(caps, engine.capabilities(), "capabilities must be constant");

    let id = TabId(1);
    engine.open_tab(id, false).unwrap();
    engine
        .open_tab(id, false)
        .expect("re-opening an open tab must be a no-op");
    engine.load_url(id, "https://example.org/").unwrap();
    engine.close_tab(id).unwrap();

    assert_eq!(
        engine.close_tab(id),
        Err(PortError::UnknownTab(1)),
        "closing an unknown tab must fail with UnknownTab"
    );
    assert_eq!(
        engine.load_url(id, "https://example.org/"),
        Err(PortError::UnknownTab(1)),
        "loading in an unknown tab must fail with UnknownTab"
    );
    for (name, r) in [
        ("go_back", engine.go_back(id)),
        ("go_forward", engine.go_forward(id)),
        ("reload", engine.reload(id)),
        ("stop", engine.stop(id)),
        ("find", engine.find(id, &crate::FindRequest::Next)),
        ("set_zoom", engine.set_zoom(id, 125)),
        ("set_muted", engine.set_muted(id, true)),
        ("set_desktop_mode", engine.set_desktop_mode(id, true)),
    ] {
        assert_eq!(r, Err(PortError::UnknownTab(1)), "{name} on an unknown tab");
    }

    // History moves with nothing to go to are harmless no-ops.
    let id = TabId(3);
    engine.open_tab(id, false).unwrap();
    engine
        .go_back(id)
        .expect("go_back with no history must be a no-op");
    engine
        .go_forward(id)
        .expect("go_forward with no history must be a no-op");
    engine
        .stop(id)
        .expect("stop with nothing loading must be a no-op");
    for request in [
        crate::FindRequest::Next,
        crate::FindRequest::Previous,
        crate::FindRequest::Stop,
    ] {
        engine
            .find(id, &request)
            .expect("find steps with no search active must be no-ops");
    }
    engine.load_url(id, "https://example.org/a").unwrap();
    engine.load_url(id, "https://example.org/b").unwrap();
    engine.go_back(id).unwrap();
    engine.go_forward(id).unwrap();
    engine.reload(id).unwrap();
    engine
        .find(id, &crate::FindRequest::Start("example".into()))
        .expect("find must accept a search on an open tab");
    engine.find(id, &crate::FindRequest::Next).unwrap();
    engine.find(id, &crate::FindRequest::Stop).unwrap();
    match engine.set_zoom(id, 125) {
        Ok(()) | Err(PortError::Unsupported) => {}
        Err(e) => panic!("set_zoom on an open tab must work or be Unsupported: {e:?}"),
    }
    match engine.set_zoom(id, 100) {
        Ok(()) | Err(PortError::Unsupported) => {}
        Err(e) => panic!("set_zoom back to 100 must work or be Unsupported: {e:?}"),
    }
    for desktop in [true, false] {
        engine
            .set_desktop_mode(id, desktop)
            .expect("set_desktop_mode must work on an open tab");
    }
    for muted in [true, false] {
        match engine.set_muted(id, muted) {
            Ok(()) | Err(PortError::Unsupported) => {}
            Err(e) => panic!("set_muted on an open tab must work or be Unsupported: {e:?}"),
        }
    }
    engine.close_tab(id).unwrap();

    let settings = crate::EnginePrivacy {
        block_third_party_cookies: true,
        send_gpc: true,
        https_only: true,
    };
    engine
        .apply_privacy(settings)
        .expect("apply_privacy must accept the most private settings");
    engine
        .clear_website_data()
        .expect("clear_website_data must succeed, even with nothing to clear");
    engine
        .clear_site_data("example.org")
        .expect("clear_site_data must succeed, even with nothing to clear");

    let private = engine.open_tab(TabId(2), true);
    if caps.private_sessions {
        private.expect("private tab must open when private_sessions is reported");
        engine.close_tab(TabId(2)).unwrap();
    } else {
        assert_eq!(private, Err(PortError::Unsupported));
    }
}

/// Check the [`ShieldsTarget`] contract.
pub fn shields_target(target: &dyn ShieldsTarget) {
    let formats = target.accepted_formats();
    assert!(!formats.is_empty(), "accepted_formats must be non-empty");

    let ok = RulePayload {
        format: formats[0],
        bytes: valid_sample(formats[0]),
    };
    target.apply(&ok).unwrap();

    let all = [
        RuleFormat::WebKitContentRules,
        RuleFormat::GeckoExtension,
        RuleFormat::PerRequestMatcher,
    ];
    if let Some(unsupported) = all.into_iter().find(|f| !formats.contains(f)) {
        let bad = RulePayload {
            format: unsupported,
            bytes: Vec::new(),
        };
        assert_eq!(target.apply(&bad), Err(PortError::Unsupported));
    }
}

/// A smallest valid payload for `format`, so targets that validate their
/// input (as real engines do) can pass the suite.
fn valid_sample(format: RuleFormat) -> Vec<u8> {
    match format {
        RuleFormat::WebKitContentRules => {
            br#"[{"trigger":{"url-filter":"conformance\\.invalid"},"action":{"type":"block"}}]"#
                .to_vec()
        }
        RuleFormat::GeckoExtension | RuleFormat::PerRequestMatcher => Vec::new(),
    }
}
