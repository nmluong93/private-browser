//! Signed list updates through the bindings. The signing key comes from a
//! fixed test seed and signs nothing else.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use ed25519_dalek::{Signer, SigningKey};
use pb_api::{ListCategory, bundle_body, bundle_signing_message};
use pb_ffi::{
    BrowserCommand, BrowserCore, BrowserError, RequestDecision, ResourceKind, default_policy,
};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

fn signed(key: &SigningKey, version: u64, list: &str) -> Vec<u8> {
    let mut b = bundle_body(version, &[(ListCategory::AdsAndTrackers, list)]).unwrap();
    b.extend_from_slice(&key.sign(&bundle_signing_message(&b)).to_bytes());
    b
}

fn core() -> Arc<BrowserCore> {
    BrowserCore::new(
        Arc::new(EngineFake(Arc::new(FakeEngine::with_capabilities(caps(
            true,
        ))))),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap()
}

#[test]
fn a_shell_installs_a_signed_update_and_refuses_a_replay() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let core = core();
    assert_eq!(core.rules_version(), None);

    let rules = core
        .compile_bundle(signed(&key, 1, "||ads.example^\n"), trusted.clone())
        .unwrap();
    core.install_rules(rules).unwrap();
    assert_eq!(core.rules_version(), Some(1));
    let matcher = core.request_matcher().unwrap();
    assert!(matcher.should_block(
        "https://ads.example/x.js".into(),
        "https://site.test/".into(),
        ResourceKind::Script
    ));

    let replay = core.compile_bundle(signed(&key, 1, ""), trusted);
    assert!(matches!(replay, Err(BrowserError::Shields { .. })));
}

#[test]
fn bad_trusted_keys_and_forged_bundles_are_refused() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let core = core();
    assert!(
        core.compile_bundle(signed(&key, 1, ""), vec![vec![1, 2, 3]])
            .is_err()
    );
    let other = SigningKey::from_bytes(&[1; 32]);
    let err = core
        .compile_bundle(
            signed(&other, 1, ""),
            vec![key.verifying_key().to_bytes().to_vec()],
        )
        .err()
        .unwrap();
    assert_eq!(
        err,
        BrowserError::Shields {
            reason: "bundle signature does not verify".into()
        }
    );
}

#[test]
fn a_restored_version_refuses_older_bundles_after_a_restart() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let core = core();
    core.restore_rules_version(5);
    assert!(
        core.compile_bundle(signed(&key, 4, ""), trusted.clone())
            .is_err()
    );
    let saved = core.compile_bundle(signed(&key, 5, ""), trusted).unwrap();
    core.install_rules(saved).unwrap();
    assert_eq!(core.rules_version(), Some(5));
}

#[test]
fn a_shell_gets_hiding_css_for_a_page_and_its_elements() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let core = core();
    let rules = core
        .compile_bundle(
            signed(&key, 1, "news.example##.promo\n##.ad-banner\n"),
            trusted,
        )
        .unwrap();
    core.install_rules(rules).unwrap();
    let matcher = core.request_matcher().unwrap();
    let page = matcher.page_cosmetics("https://news.example/".into());
    assert_eq!(page.hide_css(), ".promo{display:none!important}\n");
    assert!(!page.generic_hide_off());
    let css = matcher.generic_cosmetics(page, vec!["ad-banner".into()], vec![]);
    assert_eq!(css, ".ad-banner{display:none!important}\n");
}

#[test]
fn a_shell_gets_popup_answers_and_rules_for_its_content_script() {
    let core = core();
    let rules = core
        .compile_rules(vec![
            "||pop.example^$popup\nnews.example##.card:has-text(Ad)\n".into(),
        ])
        .unwrap();
    core.install_rules(rules).unwrap();
    let matcher = core.request_matcher().unwrap();
    let news = "https://news.example/";
    let popup = |url: &str| matcher.decide(url.into(), news.into(), ResourceKind::Popup);
    assert_eq!(popup("https://pop.example/w"), RequestDecision::Block);
    assert_eq!(popup("https://shop.example/"), RequestDecision::Allow);
    assert_eq!(
        matcher.page_cosmetics(news.into()).procedural_rules(),
        r#"[{"selector":[{"type":"css-selector","arg":".card"},{"type":"has-text","arg":"Ad"}]}]"#
    );
    let other = matcher.page_cosmetics("https://other.example/".into());
    assert_eq!(other.procedural_rules(), "[]");
}

#[test]
fn a_shell_gets_the_scriptlet_script_for_a_page() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let resources = r#"[{"name":"set-constant.js","kind":"template","content":"ZnVuY3Rpb24gc2V0Q29uc3RhbnQobmFtZSwgdmFsdWUpIHsgd2luZG93W25hbWVdID0gdmFsdWU7IH0="}]"#;
    let mut bundle = bundle_body(
        1,
        &[
            (
                ListCategory::AdsAndTrackers,
                "news.example##+js(set-constant, adsOn, no)\n",
            ),
            (ListCategory::Resources, resources),
        ],
    )
    .unwrap();
    bundle.extend_from_slice(&key.sign(&bundle_signing_message(&bundle)).to_bytes());
    let core = core();
    let news = || "https://news.example/".to_owned();
    assert!(core.page_script(news(), news()).is_empty());
    core.install_rules(core.compile_bundle(bundle, trusted).unwrap())
        .unwrap();
    assert!(
        core.page_script(news(), news())
            .contains(r#"setConstant("adsOn", "no")"#)
    );
    let other = || "https://other.example/".to_owned();
    assert!(core.page_script(other(), other()).is_empty());
}

#[test]
fn a_per_request_shell_serves_redirect_stand_ins() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let resources = r#"[{"name":"noop.js","kind":{"mime":"application/javascript"},"content":"KGZ1bmN0aW9uKCl7fSkoKTs="}]"#;
    let mut bundle = bundle_body(
        1,
        &[
            (
                ListCategory::AdsAndTrackers,
                "||analytics.example^$script,redirect=noop.js\n||ads.example^\n",
            ),
            (ListCategory::Resources, resources),
        ],
    )
    .unwrap();
    bundle.extend_from_slice(&key.sign(&bundle_signing_message(&bundle)).to_bytes());
    let core = core();
    core.install_rules(core.compile_bundle(bundle, trusted).unwrap())
        .unwrap();
    let matcher = core.request_matcher().unwrap();
    let ask = |url: &str| {
        matcher.decide(
            url.into(),
            "https://site.test/".into(),
            ResourceKind::Script,
        )
    };
    assert_eq!(
        ask("https://analytics.example/ga.js"),
        RequestDecision::Redirect {
            data_url: "data:application/javascript;base64,KGZ1bmN0aW9uKCl7fSkoKTs=".into()
        }
    );
    assert_eq!(ask("https://ads.example/a.js"), RequestDecision::Block);
    assert_eq!(ask("https://cdn.test/app.js"), RequestDecision::Allow);
    // Shells that only cancel still block the redirected request.
    assert!(matcher.should_block(
        "https://analytics.example/ga.js".into(),
        "https://site.test/".into(),
        ResourceKind::Script
    ));
}

#[test]
fn a_shell_cleans_links_with_list_parameters() {
    let key = SigningKey::from_bytes(&[42; 32]);
    let trusted = vec![key.verifying_key().to_bytes().to_vec()];
    let bundle = signed(&key, 1, "$removeparam=gad_source\n");
    let core = core();
    core.install_rules(core.compile_bundle(bundle, trusted).unwrap())
        .unwrap();
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://news.example/".into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    assert_eq!(
        core.clean_link(
            tab,
            "https://a.example/?gad_source=1&q=2".into(),
            String::new()
        ),
        Some("https://a.example/?q=2".into())
    );
    assert_eq!(
        core.clean_link(tab, "https://a.example/?q=2".into(), String::new()),
        None
    );
}
