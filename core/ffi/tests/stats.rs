//! The protection summary through the bindings (ADR 0023).

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{BrowserCommand, BrowserCore, EngineEventInfo, ProtectionStatsInfo, default_policy};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

fn new_core() -> Arc<BrowserCore> {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    BrowserCore::new(
        Arc::new(EngineFake(engine)),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap()
}

#[test]
fn a_shell_counts_blocks_and_keeps_them_across_launches() {
    let core = new_core();
    core.set_stats_day(20_000);
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://news.example/".into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.handle_engine_event(EngineEventInfo::RequestsBlocked { tab, count: 4 });
    let want = ProtectionStatsInfo {
        blocked_today: 4,
        blocked_this_week: 4,
        blocked_total: 4,
    };
    assert_eq!(core.protection_stats(), want);
    let saved = core.export_session();
    let next = new_core();
    next.set_stats_day(20_000);
    next.restore_session(saved).unwrap();
    assert_eq!(next.protection_stats(), want);
}
