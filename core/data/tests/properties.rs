//! Property tests: page URLs and titles come from the web, so any string
//! must round-trip or be rejected cleanly, never panic.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pb_data::{DataStore, Error, HistoryUpdate, MAX_TITLE_BYTES};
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
    fn any_url_and_title_round_trip_or_are_rejected(
        url in "\\PC{0,200}",
        title in proptest::option::of("\\PC{0,300}"),
    ) {
        let mut s = store();
        let update = HistoryUpdate { url: url.clone(), title: title.clone(), new_visit: true };
        match s.record(&[update]) {
            Ok(()) => {
                let h = s.history(5, 0).unwrap();
                prop_assert_eq!(h.len(), 1);
                prop_assert_eq!(&h[0].url, &url);
                prop_assert_eq!(&h[0].title, &title);
            }
            Err(e) => prop_assert_eq!(e, Error::TooLong),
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
    fn titles_over_the_limit_are_rejected(extra in 1usize..64) {
        let mut s = store();
        let update = HistoryUpdate {
            url: "https://a.test/".into(),
            title: Some("t".repeat(MAX_TITLE_BYTES + extra)),
            new_visit: true,
        };
        prop_assert_eq!(s.record(&[update]), Err(Error::TooLong));
    }
}
