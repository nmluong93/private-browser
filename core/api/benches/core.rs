//! Benchmarks for the core's per-action hot paths: applying a command and
//! taking the state snapshot the UI renders, with many tabs open.
//!
//! Run with `cargo bench -p pb-api`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use pb_api::{Command, Core, EngineCapabilities, EngineEvent, PrivacyPolicy};
use pb_ports::RuleFormat;
use pb_ports::fakes::{FakeEngine, FakePlatform, RecordingShieldsTarget};

const TABS: usize = 100;

fn core_with_tabs() -> Core {
    let caps = EngineCapabilities {
        declarative_rules: true,
        private_sessions: true,
        ..EngineCapabilities::default()
    };
    let engine = Arc::new(FakeEngine::with_capabilities(caps));
    let target = Arc::new(RecordingShieldsTarget::new(vec![
        RuleFormat::WebKitContentRules,
    ]));
    let mut core = Core::new(engine, target, PrivacyPolicy::default()).unwrap();
    // A known day, so tab-use tracking (ADR 0024) runs as in the app.
    core.set_stats_day(20_000);
    for i in 0..TABS {
        core.dispatch(Command::OpenTab {
            url: Some(format!(
                "https://site{i}.example/a/long/path/to/an/article?id={i}"
            )),
            private: false,
        })
        .unwrap();
    }
    core
}

fn bench(c: &mut Criterion) {
    let mut core = core_with_tabs();
    let tab = core.snapshot().tabs()[TABS / 2].id;

    c.bench_function("snapshot_100_tabs", |b| {
        b.iter(|| black_box(core.snapshot()));
    });
    c.bench_function("dispatch_activate_100_tabs", |b| {
        b.iter(|| black_box(core.dispatch(Command::ActivateTab(tab)).unwrap()));
    });
    c.bench_function("dispatch_navigate_100_tabs", |b| {
        b.iter(|| {
            black_box(
                core.dispatch(Command::Navigate {
                    tab,
                    url: "https://news.example/story?id=1&utm_source=x".into(),
                })
                .unwrap(),
            )
        });
    });
    c.bench_function("dispatch_move_tab_100_tabs", |b| {
        let mut to = 0;
        b.iter(|| {
            to = (to + 37) % TABS;
            black_box(core.dispatch(Command::MoveTab { tab, to }).unwrap())
        });
    });
    c.bench_function("close_others_and_reopen_100_tabs", |b| {
        b.iter_batched(
            core_with_tabs,
            |mut core| {
                let keep = core.snapshot().tabs()[0].id;
                core.dispatch(Command::CloseOtherTabs(keep)).unwrap();
                black_box(core.dispatch(Command::ReopenClosedTab).unwrap())
            },
            criterion::BatchSize::LargeInput,
        );
    });
    c.bench_function("wake_tab_over_live_budget_100_tabs", |b| {
        // Each switch wakes a sleeping tab; once it loads, the oldest sleeps.
        let ids: Vec<_> = core.snapshot().tabs().iter().map(|t| t.id).collect();
        let mut i = 0;
        b.iter(|| {
            i = (i + 1) % TABS;
            core.dispatch(Command::ActivateTab(ids[i])).unwrap();
            // The load ends; the oldest live tab goes to sleep.
            black_box(core.handle_engine_event(EngineEvent::LoadFinished(ids[i])))
        });
    });
    c.bench_function("find_tabs_100_tabs", |b| {
        let snap = core.snapshot();
        b.iter(|| black_box(snap.find_tabs(black_box("ARTICLE?id=99"), None, 8)));
    });
    c.bench_function("find_tabs_100_tabs_non_ascii", |b| {
        let snap = core.snapshot();
        b.iter(|| black_box(snap.find_tabs(black_box("ÉTUDE"), None, 8)));
    });
    c.bench_function("engine_event_blocked_100_tabs", |b| {
        // Each blocked request also counts towards the protection summary.
        b.iter(|| {
            black_box(core.handle_engine_event(EngineEvent::RequestsBlocked { tab, count: 1 }))
        });
    });
    c.bench_function("address_bar_rows_100_tabs", |b| {
        let saved: Vec<pb_api::Suggestion> = (0..8)
            .map(|i| pb_api::Suggestion {
                url: format!("https://site{i}.example/saved/page"),
                title: Some(format!("Saved page {i}")),
                bookmarked: i % 2 == 0,
            })
            .collect();
        b.iter(|| {
            black_box(core.address_bar_rows(black_box("site9"), false, Some(tab), &saved, 8))
        });
    });
    c.bench_function("engine_event_progress_100_tabs", |b| {
        let mut percent = 0u8;
        b.iter(|| {
            percent = (percent + 1) % 100;
            black_box(core.handle_engine_event(EngineEvent::Progress { tab, percent }))
        });
    });
    c.bench_function("address_bar_classify", |b| {
        b.iter(|| black_box(core.classify_address_bar(black_box("news.example/world/story?id=7"))));
    });
    c.bench_function("address_bar_classify_search", |b| {
        b.iter(|| black_box(core.classify_address_bar(black_box("private browser benchmarks"))));
    });
    c.bench_function("duplicate_tabs_100_tabs", |b| {
        // "Close duplicate tabs" scans every tab once.
        let snap = core.snapshot();
        b.iter(|| black_box(snap.duplicate_tabs(false)));
    });
    c.bench_function("url_changed_zoomed_site_100_tabs", |b| {
        // A tab moving between a zoomed site and an unzoomed one: the core
        // looks up each site's zoom and sets it on the view.
        let urls = ["https://site0.example/a", "https://other.example/b"];
        core.handle_engine_event(EngineEvent::UrlChanged {
            tab,
            url: urls[0].to_owned(),
        });
        core.zoom_in(tab).unwrap();
        let mut i = 0;
        b.iter(|| {
            i ^= 1;
            black_box(core.handle_engine_event(EngineEvent::UrlChanged {
                tab,
                url: urls[i].to_owned(),
            }))
        });
    });
    core.start_fingerprinting(&FakePlatform::new(1)).unwrap();
    c.bench_function("fingerprint_plan", |b| {
        b.iter(|| {
            black_box(
                core.fingerprint_plan(tab, black_box("https://www.news.example/world/story?id=7"))
                    .unwrap(),
            )
        });
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
