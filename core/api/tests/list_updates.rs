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

const KINDS: [EngineKind; 3] = support::ALL_KINDS;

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
        EngineKind::Gecko => b.gecko.would_block(url, "https://site.test/", "script"),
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
fn per_request_and_gecko_engines_get_hiding_css_and_webkit_compiles_it_in() {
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
            // Gecko's compiled rules cannot hide elements: the core does.
            EngineKind::Gecko => {
                assert_eq!(css, ".promo{display:none!important}\n");
                assert!(b.core.cosmetic_matcher().is_some());
            }
        }
    }
}

/// `function setConstant(name, value) { window[name] = value; }` as a
/// scriptlet resource, base64 as resources store it.
const SET_CONSTANT: &str = r#"[{"name":"set-constant.js","aliases":["set-constant"],"kind":"template","content":"ZnVuY3Rpb24gc2V0Q29uc3RhbnQobmFtZSwgdmFsdWUpIHsgd2luZG93W25hbWVdID0gdmFsdWU7IH0="}]"#;

fn with_resources(key: &SigningKey, version: u64, rules: &str, resources: &str) -> Vec<u8> {
    let mut b = bundle_body(
        version,
        &[
            (ListCategory::AdsAndTrackers, rules),
            (ListCategory::Resources, resources),
        ],
    )
    .unwrap();
    let sig = key.sign(&bundle_signing_message(&b));
    b.extend_from_slice(&sig.to_bytes());
    b
}

#[test]
fn scriptlets_from_a_signed_bundle_run_on_every_engine() {
    for kind in KINDS {
        let mut b = fresh(kind);
        let page = "https://news.example/story";
        assert!(b.core.page_script(page, page).is_empty());
        let bundle = with_resources(
            &publisher(),
            1,
            "news.example##+js(set-constant, adsOn, no)\n||ads.example^\n",
            SET_CONSTANT,
        );
        b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
        let script = b.core.page_script(page, page);
        assert!(script.contains(r#"setConstant("adsOn", "no")"#), "{kind:?}");
        let shop = "https://shop.example/";
        assert!(b.core.page_script(shop, shop).is_empty());
        // A news.example frame inside another site gets its rules too.
        assert!(!b.core.page_script(shop, page).is_empty(), "{kind:?}");
        // Blocking from the same bundle still works.
        assert!(blocks(&b, "https://ads.example/a.js"), "{kind:?}");
    }
}

#[test]
fn shields_off_for_a_site_turns_its_scriptlets_off() {
    let mut b = fresh(EngineKind::PerRequest);
    let bundle = with_resources(
        &publisher(),
        1,
        "news.example##+js(set-constant, adsOn, no)\nother.example##+js(set-constant, x, y)\n",
        SET_CONSTANT,
    );
    b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
    let mut off = b.core.site_exceptions().clone();
    off.insert("news.example").unwrap();
    b.core.set_site_exceptions(off).unwrap();
    let news = "https://news.example/";
    assert!(b.core.page_script(news, news).is_empty());
    // Shields follow the tab's page: frames on an excepted page get
    // nothing, and an excepted site framed elsewhere keeps its scriptlets.
    assert!(
        b.core
            .page_script(news, "https://other.example/frame")
            .is_empty()
    );
    assert!(
        !b.core
            .page_script("https://shop.example/", "https://news.example/embed")
            .is_empty()
    );
}

#[test]
fn a_bundle_without_resources_injects_nothing() {
    let mut b = fresh(EngineKind::PerRequest);
    let bundle = signed(
        &publisher(),
        1,
        "news.example##+js(set-constant, adsOn, no)\n",
    );
    b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
    let news = "https://news.example/";
    assert!(b.core.page_script(news, news).is_empty());
}

#[test]
fn a_bundle_with_malformed_resources_is_refused_whole() {
    let mut b = fresh(EngineKind::PerRequest);
    let good = signed(&publisher(), 1, "||one.example^\n");
    b.core.install_bundle(prepare(&b, good).unwrap()).unwrap();
    let bad = with_resources(&publisher(), 2, "||two.example^\n", "{not json");
    assert_eq!(
        prepare(&b, bad).err(),
        Some(Error::Shields(ShieldsError::ResourcesMalformed))
    );
    assert_eq!(b.core.rules_version(), Some(1));
    assert!(blocks(&b, "https://one.example/a.js"));
}

#[test]
fn regression_rules_installed_without_a_bundle_drop_the_old_scriptlets() {
    for kind in KINDS {
        let mut b = fresh(kind);
        let bundle = with_resources(
            &publisher(),
            1,
            "news.example##+js(set-constant, adsOn, no)\n",
            SET_CONSTANT,
        );
        b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
        let news = "https://news.example/";
        assert!(!b.core.page_script(news, news).is_empty(), "{kind:?}");
        let lists = vec![pb_api::FilterList::new("||ads.example^\n").unwrap()];
        let compiled = pb_api::compile(b.core.blocking_strategy(), lists).unwrap();
        b.core.install_rules(compiled).unwrap();
        assert!(b.core.page_script(news, news).is_empty(), "{kind:?}");
    }
}

/// A WebKit rule store that accepts the first rule set, then refuses.
struct FailsAfterFirst(std::sync::atomic::AtomicBool);

impl pb_api::ShieldsTarget for FailsAfterFirst {
    fn accepted_formats(&self) -> Vec<pb_ports::RuleFormat> {
        vec![pb_ports::RuleFormat::WebKitContentRules]
    }
    fn apply(&self, _: &pb_ports::RulePayload) -> Result<(), pb_api::PortError> {
        if self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Err(pb_api::PortError::Unsupported);
        }
        Ok(())
    }
}

#[test]
fn regression_a_failed_install_keeps_the_old_scriptlets_with_the_old_rules() {
    let target = std::sync::Arc::new(FailsAfterFirst(Default::default()));
    let mut core = pb_api::Core::new(
        std::sync::Arc::new(FakeEngine::with_capabilities(caps(EngineKind::WebKit))),
        target,
        pb_api::PrivacyPolicy::default(),
    )
    .unwrap();
    let request = core.bundle_request();
    let bundle = with_resources(
        &publisher(),
        1,
        "news.example##+js(set-constant, adsOn, no)\n",
        SET_CONSTANT,
    );
    core.install_bundle(compile_bundle(&request, &bundle, &keys()).unwrap())
        .unwrap();
    let news = "https://news.example/";
    assert!(!core.page_script(news, news).is_empty());

    let lists = vec![pb_api::FilterList::new("||ads.example^\n").unwrap()];
    let compiled = pb_api::compile(core.blocking_strategy(), lists).unwrap();
    assert!(core.install_rules(compiled).is_err());
    assert!(!core.page_script(news, news).is_empty());
    assert_eq!(core.rules_version(), Some(1));
}

#[test]
fn rules_installed_without_a_bundle_drop_geckos_old_hiding_rules() {
    let mut b = fresh(EngineKind::Gecko);
    let bundle = signed(&publisher(), 1, "news.example##.promo\n");
    b.core.install_bundle(prepare(&b, bundle).unwrap()).unwrap();
    let news = "https://news.example/";
    assert!(!b.core.page_cosmetics(news).hide_css.is_empty());
    let lists = vec![pb_api::FilterList::new("||ads.example^\n").unwrap()];
    let compiled = pb_api::compile(b.core.blocking_strategy(), lists).unwrap();
    b.core.install_rules(compiled).unwrap();
    assert!(b.core.page_cosmetics(news).hide_css.is_empty());
}
