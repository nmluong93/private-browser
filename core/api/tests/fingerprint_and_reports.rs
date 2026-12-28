//! Fingerprinting plans and breakage reports, end to end against fakes.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{BreakageKind, Command, Error, PrivacyPolicy, TabId};
use pb_ports::fakes::{FakeEngine, FakePlatform};
use serde_json::Value;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    )
}

fn started() -> Browser {
    let mut b = browser();
    b.core.start_fingerprinting(&FakePlatform::new(1)).unwrap();
    b
}

fn open(b: &mut Browser, url: &str, private: bool) -> TabId {
    let s = b
        .core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap();
    s.tabs().last().unwrap().id
}

#[test]
fn every_page_of_a_site_gets_one_plan_and_other_sites_another() {
    let mut b = started();
    let t = open(&mut b, "https://news.example/", false);
    let a = b
        .core
        .fingerprint_plan(t, "https://news.example/a")
        .unwrap()
        .unwrap();
    let a2 = b
        .core
        .fingerprint_plan(t, "https://www.news.example/b?q=1")
        .unwrap()
        .unwrap();
    let other = b
        .core
        .fingerprint_plan(t, "https://shop.example/")
        .unwrap()
        .unwrap();
    assert_eq!(a, a2);
    assert_ne!(a.seed, other.seed);
}

#[test]
fn private_and_normal_tabs_cannot_be_linked() {
    let mut b = started();
    let normal = open(&mut b, "https://a.example/", false);
    let private = open(&mut b, "https://a.example/", true);
    let n = b
        .core
        .fingerprint_plan(normal, "https://a.example/")
        .unwrap()
        .unwrap();
    let p = b
        .core
        .fingerprint_plan(private, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_ne!(n.seed, p.seed);
}

#[test]
fn closing_the_last_private_tab_starts_a_new_private_identity() {
    let mut b = started();
    let normal = open(&mut b, "https://a.example/", false);
    let p1 = open(&mut b, "https://a.example/", true);
    let before = b
        .core
        .fingerprint_plan(p1, "https://a.example/")
        .unwrap()
        .unwrap();
    let n_before = b
        .core
        .fingerprint_plan(normal, "https://a.example/")
        .unwrap()
        .unwrap();
    // Two private tabs: closing one keeps the private session.
    let p2 = open(&mut b, "https://a.example/", true);
    b.core.dispatch(Command::CloseTab(p1)).unwrap();
    let same = b
        .core
        .fingerprint_plan(p2, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_eq!(same, before);
    b.core.dispatch(Command::CloseTab(p2)).unwrap();
    let p3 = open(&mut b, "https://a.example/", true);
    let after = b
        .core
        .fingerprint_plan(p3, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_ne!(after.seed, before.seed);
    // Normal tabs keep theirs.
    let n_after = b
        .core
        .fingerprint_plan(normal, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_eq!(n_after, n_before);
}

#[test]
fn closing_private_tabs_before_fingerprinting_starts_is_harmless() {
    let mut b = browser();
    let p = open(&mut b, "https://a.example/", true);
    b.core.dispatch(Command::CloseTab(p)).unwrap();
    b.core.start_fingerprinting(&FakePlatform::new(1)).unwrap();
    let p = open(&mut b, "https://a.example/", true);
    assert!(
        b.core
            .fingerprint_plan(p, "https://a.example/")
            .unwrap()
            .is_some()
    );
}

#[test]
fn leaving_private_browsing_starts_a_new_private_identity() {
    let mut b = started();
    let p = open(&mut b, "https://a.example/", true);
    let _p2 = open(&mut b, "https://b.example/", true);
    let before = b
        .core
        .fingerprint_plan(p, "https://a.example/")
        .unwrap()
        .unwrap();
    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let p = open(&mut b, "https://a.example/", true);
    let after = b
        .core
        .fingerprint_plan(p, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_ne!(before.seed, after.seed);
}

#[test]
fn burn_gives_every_site_a_new_identity() {
    let mut b = started();
    let t = open(&mut b, "https://a.example/", false);
    let before = b
        .core
        .fingerprint_plan(t, "https://a.example/")
        .unwrap()
        .unwrap();
    b.core.burn().unwrap();
    let t = open(&mut b, "https://a.example/", false);
    let after = b
        .core
        .fingerprint_plan(t, "https://a.example/")
        .unwrap()
        .unwrap();
    assert_ne!(before.seed, after.seed);
}

#[test]
fn no_plan_when_off_for_non_web_pages_or_where_shields_are_off() {
    let mut b = started();
    let t = open(&mut b, "https://a.example/", false);
    assert!(b.core.fingerprint_plan(t, "about:blank").unwrap().is_none());
    b.core.set_site_shields(t, false).unwrap();
    assert!(
        b.core
            .fingerprint_plan(t, "https://a.example/x")
            .unwrap()
            .is_none()
    );
    assert!(
        b.core
            .fingerprint_plan(t, "https://b.example/")
            .unwrap()
            .is_some()
    );
    b.core
        .set_policy(PrivacyPolicy {
            block_fingerprinting: false,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    assert!(
        b.core
            .fingerprint_plan(t, "https://b.example/")
            .unwrap()
            .is_none()
    );
}

#[test]
fn regression_pages_never_load_unprotected_if_the_shell_forgot_to_start() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/", false);
    assert_eq!(
        b.core.fingerprint_plan(t, "https://a.example/"),
        Err(Error::FingerprintingNotStarted)
    );
}

#[test]
fn a_breakage_report_holds_the_site_and_settings_only() {
    let mut b = started();
    let t = open(
        &mut b,
        "https://www.shop.example/cart/42?session=secret#pay",
        false,
    );
    let r = b
        .core
        .breakage_report(t, BreakageKind::Checkout, "1.0.0")
        .unwrap();
    assert_eq!(r.site(), "shop.example");
    let body = std::str::from_utf8(r.body()).unwrap();
    for leak in ["cart", "42", "secret", "pay", "www."] {
        assert!(!body.contains(leak), "{leak} leaked into {body}");
    }
    let v: Value = serde_json::from_slice(r.body()).unwrap();
    assert_eq!(v["kind"], "checkout");
    assert_eq!(v["shields"]["on"], true);
    assert_eq!(v["shields"]["strategy"], "per-request");
    assert!(!format!("{r:?}").contains("shop"));
}

#[test]
fn a_report_shows_shields_off_for_an_excepted_site() {
    let mut b = started();
    let t = open(&mut b, "https://a.example/", false);
    b.core.set_site_shields(t, false).unwrap();
    let r = b
        .core
        .breakage_report(t, BreakageKind::Layout, "1.0")
        .unwrap();
    let v: Value = serde_json::from_slice(r.body()).unwrap();
    assert_eq!(v["shields"]["on"], false);
}

#[test]
fn private_tabs_and_bad_input_cannot_make_a_report() {
    let mut b = started();
    let p = open(&mut b, "https://a.example/", true);
    assert_eq!(
        b.core.breakage_report(p, BreakageKind::Other, "1.0"),
        Err(Error::PrivateTab)
    );
    let n = open(&mut b, "https://a.example/", false);
    assert_eq!(
        b.core
            .breakage_report(n, BreakageKind::Other, "1.0\n\"x\":1"),
        Err(Error::InvalidInput)
    );
}
