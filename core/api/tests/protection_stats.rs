//! The protection summary (ADR 0023): blocked counts for today, the week
//! and in total, from normal tabs only, saved as counts and day numbers.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, DataError, EngineEvent, Error, MAX_STATS_BYTES, ProtectionStats, STATS_DAYS, TabId,
};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    b.core.set_stats_day(20_000);
    b
}

fn open(b: &mut Browser, private: bool) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some("https://news.example/".into()),
            private,
        })
        .unwrap()
        .active()
        .unwrap()
}

fn block(b: &mut Browser, tab: TabId, count: u32) {
    b.core
        .handle_engine_event(EngineEvent::RequestsBlocked { tab, count });
}

fn stats(today: u64, week: u64, total: u64) -> ProtectionStats {
    ProtectionStats {
        blocked_today: today,
        blocked_this_week: week,
        blocked_total: total,
    }
}

#[test]
fn blocks_in_normal_tabs_are_counted_by_day() {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 3);
    block(&mut b, t, 2);
    assert_eq!(b.core.protection_stats(), stats(5, 5, 5));
    b.core.set_stats_day(20_001);
    block(&mut b, t, 4);
    assert_eq!(b.core.protection_stats(), stats(4, 9, 9));
    b.core.set_stats_day(20_001 + STATS_DAYS as u32);
    assert_eq!(b.core.protection_stats(), stats(0, 0, 9));
}

#[test]
fn private_tabs_leave_no_count() {
    let mut b = browser();
    let p = open(&mut b, true);
    block(&mut b, p, 7);
    assert_eq!(b.core.protection_stats(), ProtectionStats::default());
}

#[test]
fn blocks_for_closed_tabs_are_ignored() {
    let mut b = browser();
    let t = open(&mut b, false);
    open(&mut b, false);
    b.core.dispatch(Command::CloseTab(t)).unwrap();
    block(&mut b, t, 3);
    assert_eq!(b.core.protection_stats().blocked_total, 0);
}

#[test]
fn burn_resets_the_counts() {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 3);
    b.core.dispatch(Command::Burn).unwrap();
    assert_eq!(b.core.protection_stats(), ProtectionStats::default());
    let t = open(&mut b, false);
    block(&mut b, t, 1);
    assert_eq!(b.core.protection_stats(), stats(1, 1, 1), "the day is kept");
}

#[test]
fn counts_survive_a_restart_and_hold_no_browsing_data() {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 6);
    b.core.set_stats_day(20_002);
    block(&mut b, t, 1);
    let bytes = b.core.export_stats();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("news"), "{text}");
    let mut fresh = browser();
    fresh.core.set_stats_day(20_002);
    assert_eq!(fresh.core.import_stats(&bytes).unwrap(), stats(1, 7, 7));
}

#[test]
fn bad_saved_stats_are_rejected_and_change_nothing() {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 2);
    let before = b.core.protection_stats();
    let too_many: Vec<String> = (0..=STATS_DAYS).map(|d| format!("[{d},1]")).collect();
    let cases: Vec<(Vec<u8>, Error)> = vec![
        (b"nope".to_vec(), DataError::Malformed.into()),
        (
            br#"{"version":9,"total":1,"days":[]}"#.to_vec(),
            DataError::UnsupportedVersion.into(),
        ),
        (
            br#"{"version":1,"total":-1,"days":[]}"#.to_vec(),
            DataError::Malformed.into(),
        ),
        (
            br#"{"version":1,"total":1,"days":[[1]]}"#.to_vec(),
            DataError::Malformed.into(),
        ),
        (
            br#"{"version":1,"total":1,"days":[[5000000000,1]]}"#.to_vec(),
            DataError::Malformed.into(),
        ),
        (
            format!(
                r#"{{"version":1,"total":1,"days":[{}]}}"#,
                too_many.join(",")
            )
            .into_bytes(),
            DataError::Malformed.into(),
        ),
        (vec![b' '; MAX_STATS_BYTES + 1], DataError::TooLarge.into()),
    ];
    for (bytes, err) in cases {
        assert_eq!(b.core.import_stats(&bytes), Err(err));
        assert_eq!(b.core.protection_stats(), before);
    }
}
