//! Property tests: page URLs and titles come from the web, so any string
//! must round-trip or be rejected cleanly, never panic.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pb_data::{DataStore, HistoryUpdate, MAX_TITLE_BYTES, MAX_URL_BYTES};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};
use proptest::prelude::*;

fn store() -> DataStore {
    DataStore::open_in_memory(
        &InMemorySecureStore::default(),
        Arc::new(FakePlatform::new(1)),
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn any_url_and_title_round_trip_or_are_skipped(
        url in "\\PC{0,200}",
        title in proptest::option::of("\\PC{0,300}"),
    ) {
        let mut s = store();
        let update = HistoryUpdate { url: url.clone(), title: title.clone(), new_visit: true };
        s.record(&[update]).unwrap();
        let h = s.history(5, 0).unwrap();
        if url.len() <= MAX_URL_BYTES && title.as_ref().is_none_or(|t| t.len() <= MAX_TITLE_BYTES) {
            prop_assert_eq!(h.len(), 1);
            prop_assert_eq!(&h[0].url, &url);
            prop_assert_eq!(&h[0].title, &title);
        } else {
            prop_assert!(h.is_empty());
        }
    }

    #[test]
    fn suggestions_never_panic_on_any_input(
        pages in proptest::collection::vec(("\\PC{1,40}", "\\PC{0,40}"), 0..20),
        input in "\\PC{0,30}",
        limit in 0usize..10,
    ) {
        let mut s = store();
        let updates: Vec<_> = pages
            .iter()
            .map(|(u, t)| HistoryUpdate { url: u.clone(), title: Some(t.clone()), new_visit: true })
            .collect();
        s.record(&updates).unwrap();
        s.warm_up().unwrap();
        let got = s.suggest(&input, limit).unwrap();
        prop_assert!(got.len() <= limit);
    }

    #[test]
    fn titles_over_the_limit_are_skipped(extra in 1usize..64) {
        let mut s = store();
        let update = HistoryUpdate {
            url: "https://a.test/".into(),
            title: Some("t".repeat(MAX_TITLE_BYTES + extra)),
            new_visit: true,
        };
        s.record(&[update]).unwrap();
        prop_assert_eq!(s.history_len().unwrap(), 0);
    }
}
