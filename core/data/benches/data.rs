//! Benchmarks: address-bar suggestions (per keystroke) over a full history,
//! recording a page load, listing history, and bookmark folders, import
//! and export with a full bookmark list.
//!
//! Run with `cargo bench -p pb-data`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::hint::black_box;
use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use pb_data::{DataStore, HistoryUpdate, MAX_BOOKMARKS, MAX_HISTORY};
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
    let mut g = c.benchmark_group("slow");
    g.sample_size(10);
    // Decrypts every page to find the site's: the cost does not depend on
    // how many pages match.
    g.bench_function("forget_site_10k_history", |b| {
        b.iter(|| black_box(s.forget_site("site42.example.com").unwrap()));
    });
    g.finish();
}

/// A bookmark file with `MAX_BOOKMARKS` links in 100 folders.
fn full_bookmark_file() -> String {
    let mut html = String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p>\n");
    let per = MAX_BOOKMARKS / 100;
    for f in 0..100 {
        html.push_str(&format!("<DT><H3>Folder {f}</H3>\n<DL><p>\n"));
        for n in 0..per {
            html.push_str(&format!(
                "<DT><A HREF=\"https://site{f}-{n}.example.com/articles/{n}\">Saved page {n} &amp; more</A>\n"
            ));
        }
        html.push_str("</DL><p>\n");
    }
    html.push_str("</DL><p>\n");
    html
}

fn empty_store() -> DataStore {
    let p = Arc::new(FakePlatform::new(1_700_000_000_000));
    DataStore::open_in_memory(&InMemorySecureStore::default(), p).unwrap()
}

fn bench_bookmarks(c: &mut Criterion) {
    let html = full_bookmark_file();
    let mut s = empty_store();
    s.import_bookmarks_html(&html, None).unwrap();
    let folder = s.folders().unwrap()[50].id;
    c.bench_function("bookmarks_in_folder_first_page_10k", |b| {
        b.iter(|| black_box(s.bookmarks_in(Some(folder), black_box(50), 0).unwrap()));
    });
    c.bench_function("add_and_remove_bookmark_10k", |b| {
        b.iter(|| {
            s.remove_bookmark("https://site0-0.example.com/articles/0")
                .unwrap();
            s.add_bookmark_in(
                black_box("https://site0-0.example.com/articles/0"),
                Some("Saved"),
                Some(folder),
            )
            .unwrap();
        });
    });
    let mut g = c.benchmark_group("slow");
    g.sample_size(10);
    g.bench_function("bookmark_import_10k", |b| {
        b.iter_batched(
            empty_store,
            |mut t| black_box(t.import_bookmarks_html(&html, None).unwrap()),
            BatchSize::PerIteration,
        );
    });
    g.bench_function("bookmark_export_10k", |b| {
        b.iter(|| black_box(s.export_bookmarks_html().unwrap()));
    });
    g.finish();
}

criterion_group!(benches, bench, bench_bookmarks);
criterion_main!(benches);
