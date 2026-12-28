//! Signed filter-list updates end to end: download (simulated), verify and
//! compile off the UI thread, install, and refuse anything untrusted or old
//! while the rules in force stay active. Runs on every engine kind.
//!
//! The signing key comes from a fixed test seed and signs nothing else.

#![allow(clippy::unwrap_used)]

mod support;

use ed25519_dalek::{Signer, SigningKey};
use pb_api::{
    CompiledBundle, Decision, Error, ListCategory, RequestInfo, ResourceType, ShieldsError,
    TrustedKeys, bundle_body, bundle_signing_message, compile_bundle,
};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

const KINDS: [EngineKind; 2] = [EngineKind::PerRequest, EngineKind::WebKit];

fn publisher() -> SigningKey {
    SigningKey::from_bytes(&[42; 32])
}

fn keys() -> TrustedKeys {
    TrustedKeys::new(&[publisher().verifying_key().to_bytes()]).unwrap()
}

fn signed(key: &SigningKey, version: u64, list: &str) -> Vec<u8> {
    let mut b = bundle_body(version, &[(ListCategory::AdsAndTrackers, list)]).unwrap();
    let sig = key.sign(&bundle_signing_message(&b));
    b.extend_from_slice(&sig.to_bytes());
    b
}

/// What a shell does on its background thread after downloading.
fn prepare(b: &Browser, bytes: Vec<u8>) -> Result<CompiledBundle, Error> {
    let request = b.core.bundle_request();
    std::thread::spawn(move || compile_bundle(&request, &bytes, &keys()))
        .join()
        .unwrap()
}

fn blocks(b: &Browser, url: &str) -> bool {
    match b.kind {
        EngineKind::PerRequest => {
            b.core.check_request(&RequestInfo::new(
                url,
                "https://site.test/",
                ResourceType::Script,
            )) == Decision::Block
        }
        EngineKind::WebKit => b.webkit.would_block(url, "https://site.test/", "script"),
    }
}

fn fresh(kind: EngineKind) -> Browser {
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

#[test]
fn a_signed_update_replaces_the_rules_on_every_engine() {
    for kind in KINDS {
        let mut b = fresh(kind);
        let v1 = prepare(&b, signed(&publisher(), 1, "||one.example^\n")).unwrap();
        b.core.install_bundle(v1).unwrap();
        assert!(blocks(&b, "https://one.example/a.js"), "{kind:?}");

        let v2 = prepare(&b, signed(&publisher(), 2, "||two.example^\n")).unwrap();
        b.core.install_bundle(v2).unwrap();
        assert_eq!(b.core.rules_version(), Some(2));
        assert!(blocks(&b, "https://two.example/a.js"), "{kind:?}");
        assert!(!blocks(&b, "https://one.example/a.js"), "{kind:?}");
    }
}

#[test]
fn a_forged_update_is_refused_and_the_old_rules_stay() {
    for kind in KINDS {
        let mut b = fresh(kind);
        b.core
            .install_bundle(prepare(&b, signed(&publisher(), 1, "||ads.example^\n")).unwrap())
            .unwrap();
        let attacker = SigningKey::from_bytes(&[7; 32]);
        let forged = signed(&attacker, 99, "");
        assert_eq!(
            prepare(&b, forged).err(),
            Some(Error::Shields(ShieldsError::BadSignature))
        );
        assert_eq!(b.core.rules_version(), Some(1));
        assert!(blocks(&b, "https://ads.example/x.js"), "{kind:?}");
    }
}

#[test]
fn regression_an_older_bundle_cannot_downgrade_the_rules() {
    for kind in KINDS {
        let mut b = fresh(kind);
        // Both verified while nothing was installed (e.g. a slow download
        // racing a newer one), then installed newest first.
        let old = prepare(&b, signed(&publisher(), 3, "")).unwrap();
        let new = prepare(&b, signed(&publisher(), 5, "||ads.example^\n")).unwrap();
        b.core.install_bundle(new).unwrap();
        assert_eq!(
            b.core.install_bundle(old).err(),
            Some(Error::Shields(ShieldsError::StaleBundle {
                offered: 3,
                installed: 5
            }))
        );
        assert!(blocks(&b, "https://ads.example/x.js"), "{kind:?}");
        // A replay of the same version is refused at verification too.
        assert!(prepare(&b, signed(&publisher(), 5, "")).is_err());
    }
}

#[test]
fn regression_an_old_bundle_cannot_win_after_a_restart() {
    for kind in KINDS {
        // The shell saved bundle 8 and its version before quitting.
        let saved = signed(&publisher(), 8, "||ads.example^\n");
        let mut b = fresh(kind);
        b.core.restore_rules_version(8);
        // A replayed older bundle arrives before the saved one is loaded.
        assert!(matches!(
            prepare(&b, signed(&publisher(), 2, "")),
            Err(Error::Shields(ShieldsError::StaleBundle { .. }))
        ));
        // The saved bundle itself still installs.
        b.core.install_bundle(prepare(&b, saved).unwrap()).unwrap();
        assert_eq!(b.core.rules_version(), Some(8));
        assert!(blocks(&b, "https://ads.example/x.js"), "{kind:?}");
        // The floor only goes up.
        b.core.restore_rules_version(1);
        assert_eq!(b.core.min_bundle_version(), 9);
    }
}

fn two_lists(key: &SigningKey, version: u64) -> Vec<u8> {
    let mut b = bundle_body(
        version,
        &[
            (ListCategory::AdsAndTrackers, "||ads.example^\n"),
            (ListCategory::CookieBanners, "||consent.example^\n"),
        ],
    )
    .unwrap();
    let sig = key.sign(&bundle_signing_message(&b));
    b.extend_from_slice(&sig.to_bytes());
    b
}

#[test]
fn cookie_banner_lists_follow_the_setting_and_rebuild_the_same_version() {
    for kind in KINDS {
        let mut b = fresh(kind);
        let saved = two_lists(&publisher(), 3);
        b.core
            .install_bundle(prepare(&b, saved.clone()).unwrap())
            .unwrap();
        assert!(blocks(&b, "https://consent.example/banner.js"), "{kind:?}");
        assert!(!b.core.rules_need_rebuild());

        let mut policy = *b.core.policy();
        policy.hide_cookie_banners = false;
        b.core.set_policy(policy).unwrap();
        assert!(b.core.rules_need_rebuild());
        // A rebuild accepts the same version, never an older one.
        assert!(prepare(&b, two_lists(&publisher(), 2)).is_err());
        // The shell compiles the saved bundle again; version 3 is accepted.
        b.core.install_bundle(prepare(&b, saved).unwrap()).unwrap();
        assert!(!b.core.rules_need_rebuild());
        assert!(!blocks(&b, "https://consent.example/banner.js"), "{kind:?}");
        assert!(blocks(&b, "https://ads.example/a.js"), "{kind:?}");
        // Without a settings change, the same version is a replay again.
        assert!(prepare(&b, two_lists(&publisher(), 3)).is_err());
    }
}

#[test]
fn per_request_engines_get_hiding_css_and_declarative_ones_compile_it_in() {
    for kind in KINDS {
        let mut b = fresh(kind);
        let bundle = signed(&publisher(), 1, "news.example##.promo\n");
        b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
        let css = b.core.page_cosmetics("https://news.example/").hide_css;
        match kind {
            EngineKind::PerRequest => assert_eq!(css, ".promo{display:none!important}\n"),
            // WebKit hides it through its content rules instead.
            EngineKind::WebKit => {
                assert!(css.is_empty());
                assert!(b.webkit.rule_count() > 0);
            }
        }
    }
}
