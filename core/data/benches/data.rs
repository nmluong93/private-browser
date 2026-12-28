//! Benchmarks: address-bar suggestions (per keystroke) over a full history,
//! recording a page load, and listing history.
//!
//! Run with `cargo bench -p pb-data`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use pb_data::{DataStore, HistoryUpdate, MAX_HISTORY};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

fn full_store() -> DataStore {
    let p = Arc::new(FakePlatform::new(1_700_000_000_000));
    let mut s = DataStore::open_in_memory(&InMemorySecureStore::default(), p).unwrap();
    let updates: Vec<_> = (0..MAX_HISTORY)
        .map(|n| HistoryUpdate {
            url: format!("https://site{n}.example.com/articles/{n}/some-long-slug"),
            title: Some(format!("Article number {n} about privacy and browsers")),
            new_visit: true,
        })
        .collect();
    s.record(&updates).unwrap();
    for n in 0..500 {
        s.add_bookmark(
            &format!("https://bookmark{n}.example.org/"),
            Some("Saved page"),
        )
        .unwrap();
    }
    s.warm_up().unwrap();
    s
}

fn bench(c: &mut Criterion) {
    let mut s = full_store();
    c.bench_function("suggest_10k_history_short_input", |b| {
        b.iter(|| black_box(s.suggest(black_box("si"), 8).unwrap()));
    });
    c.bench_function("suggest_10k_history_long_input", |b| {
        b.iter(|| black_box(s.suggest(black_box("site4321.example"), 8).unwrap()));
    });
    c.bench_function("record_one_visit_full_history", |b| {
        let visit = [HistoryUpdate {
            url: "https://repeat.example/".into(),
            title: Some("Repeat".into()),
            new_visit: true,
        }];
        b.iter(|| s.record(black_box(&visit)).unwrap());
    });
    // A page not in history yet: the store is full, so the oldest page
    // is evicted, which reads the sealed visit order (ADR 0016).
    c.bench_function("record_new_page_full_history", |b| {
        let mut n = 0u64;
        b.iter(|| {
            n += 1;
            let visit = [HistoryUpdate {
                url: format!("https://new{n}.example/"),
                title: None,
                new_visit: true,
            }];
            s.record(black_box(&visit)).unwrap();
        });
    });
    c.bench_function("history_first_page_full_history", |b| {
        b.iter(|| black_box(s.history(black_box(50), 0).unwrap()));
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
