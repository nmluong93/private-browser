//! Signed filter-list bundles: only a trusted, newer, well-formed bundle
//! is accepted.
//!
//! The signing keys here come from fixed test seeds; they sign nothing
//! outside these tests.

#![allow(clippy::unwrap_used)]

use ed25519_dalek::{Signer, SigningKey};
use pb_shields::{
    BlockingStrategy, Error, ListCategory, MAX_BUNDLE_BYTES, MAX_LISTS, TrustedKeys, bundle_body,
    bundle_signing_message, compile, verify_bundle,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn trusted(keys: &[&SigningKey]) -> TrustedKeys {
    let pubs: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    TrustedKeys::new(&pubs).unwrap()
}

fn sign(k: &SigningKey, body: &[u8]) -> Vec<u8> {
    let sig = k.sign(&bundle_signing_message(body));
    let mut out = body.to_vec();
    out.extend_from_slice(&sig.to_bytes());
    out
}

fn ads(lists: &[&'static str]) -> Vec<(ListCategory, &'static str)> {
    lists
        .iter()
        .map(|l| (ListCategory::AdsAndTrackers, *l))
        .collect()
}

fn bundle(k: &SigningKey, version: u64, lists: &[&'static str]) -> Vec<u8> {
    sign(k, &bundle_body(version, &ads(lists)).unwrap())
}

#[test]
fn a_signed_bundle_unpacks_and_compiles() {
    let k = key(1);
    let b = bundle(&k, 7, &["||ads.example^\n", "||track.example^\n"]);
    let v = verify_bundle(&b, &trusted(&[&k]), Some(6)).unwrap();
    assert_eq!(v.version, 7);
    assert_eq!(v.lists.len(), 2);
    assert_eq!(v.lists[0].1.text(), "||ads.example^\n");
    compile(BlockingStrategy::PerRequest, v.select(true)).unwrap();
}

#[test]
fn a_bundle_signed_by_an_unknown_key_is_rejected() {
    let b = bundle(&key(2), 1, &["||ads.example^\n"]);
    assert_eq!(
        verify_bundle(&b, &trusted(&[&key(1)]), None).err(),
        Some(Error::BadSignature)
    );
}

#[test]
fn either_of_two_trusted_keys_may_sign_during_rotation() {
    let (old, new) = (key(1), key(3));
    let keys = trusted(&[&old, &new]);
    assert!(verify_bundle(&bundle(&old, 1, &[]), &keys, None).is_ok());
    assert!(verify_bundle(&bundle(&new, 2, &[]), &keys, Some(1)).is_ok());
}

#[test]
fn regression_a_replayed_or_older_bundle_cannot_roll_rules_back() {
    let k = key(1);
    let keys = trusted(&[&k]);
    let old = bundle(&k, 4, &["||ads.example^\n"]);
    assert_eq!(
        verify_bundle(&old, &keys, Some(4)).err(),
        Some(Error::StaleBundle {
            offered: 4,
            installed: 4
        })
    );
    assert!(matches!(
        verify_bundle(&old, &keys, Some(9)),
        Err(Error::StaleBundle { .. })
    ));
}

#[test]
fn a_first_install_takes_any_version_and_updates_must_be_newer() {
    let k = key(1);
    let keys = trusted(&[&k]);
    assert!(verify_bundle(&bundle(&k, 0, &[]), &keys, None).is_ok());
    assert!(verify_bundle(&bundle(&k, 5, &[]), &keys, Some(4)).is_ok());
}

#[test]
fn any_changed_byte_breaks_the_signature() {
    let k = key(1);
    let keys = trusted(&[&k]);
    let b = bundle(&k, 1, &["||ads.example^\n"]);
    for i in 0..b.len() {
        let mut t = b.clone();
        t[i] ^= 0x01;
        assert!(verify_bundle(&t, &keys, None).is_err(), "byte {i}");
    }
}

#[test]
fn a_signature_over_the_body_without_the_domain_is_rejected() {
    let k = key(1);
    let body = bundle_body(1, &[]).unwrap();
    let mut b = body.clone();
    b.extend_from_slice(&k.sign(&body).to_bytes());
    assert_eq!(
        verify_bundle(&b, &trusted(&[&k]), None).err(),
        Some(Error::BadSignature)
    );
}

#[test]
fn oversized_and_truncated_bundles_are_rejected_before_parsing() {
    let keys = trusted(&[&key(1)]);
    let huge = vec![0u8; MAX_BUNDLE_BYTES + 1];
    assert!(matches!(
        verify_bundle(&huge, &keys, None),
        Err(Error::BundleTooLarge { .. })
    ));
    for len in [0, 10, 64, 81] {
        assert!(verify_bundle(&vec![0u8; len], &keys, None).is_err());
    }
}

#[test]
fn signed_but_malformed_bodies_are_rejected() {
    let k = key(1);
    let keys = trusted(&[&k]);
    let good = bundle_body(1, &ads(&["||a.example^\n"])).unwrap();

    let mut extra = good.clone();
    extra.push(0);
    assert_eq!(
        verify_bundle(&sign(&k, &extra), &keys, None).err(),
        Some(Error::BundleMalformed)
    );

    let mut bad_magic = good.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        verify_bundle(&sign(&k, &bad_magic), &keys, None).err(),
        Some(Error::BundleMalformed)
    );

    let mut bad_utf8 = bundle_body(1, &ads(&["ab"])).unwrap();
    let last = bad_utf8.len() - 1;
    bad_utf8[last] = 0xFF;
    assert_eq!(
        verify_bundle(&sign(&k, &bad_utf8), &keys, None).err(),
        Some(Error::BundleMalformed)
    );

    let mut too_many = bundle_body(1, &[]).unwrap();
    let n = u16::try_from(MAX_LISTS + 1).unwrap().to_be_bytes();
    too_many[16..18].copy_from_slice(&n);
    assert!(matches!(
        verify_bundle(&sign(&k, &too_many), &keys, None),
        Err(Error::TooManyLists { .. })
    ));

    let mut lying_len = bundle_body(1, &ads(&["ab"])).unwrap();
    lying_len[19..23].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(verify_bundle(&sign(&k, &lying_len), &keys, None).is_err());
}

#[test]
fn trusted_keys_must_be_valid_and_bounded() {
    assert_eq!(TrustedKeys::new(&[]).err(), Some(Error::InvalidTrustedKey));
    // The identity point is a weak key: anyone could forge for it.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    assert_eq!(
        TrustedKeys::new(&[identity]).err(),
        Some(Error::InvalidTrustedKey)
    );
    let k = key(1).verifying_key().to_bytes();
    assert!(TrustedKeys::new(&[k; 5]).is_err());
    assert_eq!(
        format!("{:?}", TrustedKeys::new(&[k]).unwrap()),
        "TrustedKeys(1)"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn hostile_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = verify_bundle(&bytes, &trusted(&[&key(1)]), None);
    }

    #[test]
    fn any_lists_round_trip(
        version in any::<u64>(),
        lists in proptest::collection::vec("\\PC{0,64}", 0..MAX_LISTS),
    ) {
        let k = key(9);
        let texts: Vec<(ListCategory, &str)> =
            lists.iter().map(|l| (ListCategory::CookieBanners, l.as_str())).collect();
        let b = sign(&k, &bundle_body(version, &texts).unwrap());
        let v = verify_bundle(&b, &trusted(&[&k]), None).unwrap();
        prop_assert_eq!(v.version, version);
        prop_assert!(v.lists.iter().all(|(c, _)| *c == ListCategory::CookieBanners));
        let got: Vec<&str> = v.lists.iter().map(|(_, l)| l.text()).collect();
        let texts: Vec<&str> = lists.iter().map(String::as_str).collect();
        prop_assert_eq!(got, texts);
    }
}

#[test]
fn cookie_banner_lists_are_left_out_when_the_setting_is_off() {
    let k = key(1);
    let body = bundle_body(
        1,
        &[
            (ListCategory::AdsAndTrackers, "||ads.example^\n"),
            (ListCategory::CookieBanners, "##.cookie-banner\n"),
        ],
    )
    .unwrap();
    let keys = trusted(&[&k]);
    let all = verify_bundle(&sign(&k, &body), &keys, None)
        .unwrap()
        .select(true);
    assert_eq!(all.len(), 2);
    let ads_only = verify_bundle(&sign(&k, &body), &keys, None)
        .unwrap()
        .select(false);
    assert_eq!(ads_only.len(), 1);
    assert_eq!(ads_only[0].text(), "||ads.example^\n");
}

#[test]
fn lists_of_an_unknown_category_are_skipped_not_rejected() {
    let k = key(1);
    let mut body = bundle_body(1, &ads(&["||a.example^\n", "##.x\n"])).unwrap();
    // Second list's category byte: header 18, first list 1 + 4 + 13 bytes.
    body[18 + 1 + 4 + 13] = 9;
    let v = verify_bundle(&sign(&k, &body), &trusted(&[&k]), None).unwrap();
    assert_eq!(v.lists.len(), 1);
}

#[test]
fn resources_travel_in_their_own_category_and_are_never_compiled_as_rules() {
    let k = key(1);
    let resources =
        r#"[{"name":"noop.js","kind":"template","content":"ZnVuY3Rpb24gbm9vcCgpIHt9"}]"#;
    let body = bundle_body(
        3,
        &[
            (ListCategory::AdsAndTrackers, "||ads.example^\n"),
            (ListCategory::Resources, resources),
        ],
    )
    .unwrap();
    let mut bytes = body.clone();
    bytes.extend_from_slice(&k.sign(&bundle_signing_message(&body)).to_bytes());
    let verified = verify_bundle(&bytes, &trusted(&[&k]), None).unwrap();
    assert_eq!(verified.resources().unwrap().len(), 1);
    let lists = verified.select(true);
    assert_eq!(lists.len(), 1);
    assert!(lists[0].text().contains("ads.example"));
}
