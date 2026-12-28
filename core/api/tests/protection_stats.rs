//! The protection summary (ADR 0023): blocked counts for today, the week
//! and in total, from normal tabs only, saved as counts and day numbers.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, PrivacyPolicy, ProtectionStats, STATS_DAYS, TabId};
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
fn counts_travel_with_the_session_and_hold_no_browsing_data() {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 6);
    b.core.set_stats_day(20_002);
    block(&mut b, t, 1);
    let saved = b.core.export_session();
    let mut fresh = browser();
    fresh.core.set_stats_day(20_002);
    fresh.core.on_launch(Some(&saved), false).unwrap();
    assert_eq!(fresh.core.protection_stats(), stats(1, 7, 7));
    let root: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    let text = root["stats"].to_string();
    assert!(
        !text.contains("news") && !text.contains("example"),
        "{text}"
    );
}

#[test]
fn damaged_counts_are_dropped_but_the_tabs_restore() {
    let too_many: Vec<String> = (0..=STATS_DAYS).map(|d| format!("[{d},1]")).collect();
    let bad = [
        r#""nope""#.to_owned(),
        r#"{"total":-1,"days":[]}"#.to_owned(),
        r#"{"total":1,"days":[[1]]}"#.to_owned(),
        r#"{"total":1,"days":[[5000000000,1]]}"#.to_owned(),
        r#"{"total":1,"days":[[20000,5]]}"#.to_owned(),
        format!(r#"{{"total":9,"days":[{}]}}"#, too_many.join(",")),
    ];
    for stats_json in bad {
        let session = format!(
            r#"{{"version":1,"active":0,"tabs":[{{"url":"https://a.example/"}}],"stats":{stats_json}}}"#
        );
        let mut b = browser();
        let snap = b.core.restore_session(session.as_bytes()).unwrap();
        assert_eq!(snap.tabs().len(), 1, "{stats_json}");
        assert_eq!(
            b.core.protection_stats(),
            ProtectionStats::default(),
            "{stats_json}"
        );
    }
}

#[test]
fn an_older_session_without_counts_still_restores() {
    let mut b = browser();
    let snap = b
        .core
        .restore_session(br#"{"version":1,"active":0,"tabs":[{"url":"https://a.example/"}]}"#)
        .unwrap();
    assert_eq!(snap.tabs().len(), 1);
}

fn saved_with_counts() -> Vec<u8> {
    let mut b = browser();
    let t = open(&mut b, false);
    block(&mut b, t, 5);
    b.core.export_session()
}

#[test]
fn a_launch_that_burns_brings_back_no_counts() {
    let saved = saved_with_counts();
    // An unfinished Burn.
    let mut b = browser();
    b.core.on_launch(Some(&saved), true).unwrap();
    assert_eq!(b.core.protection_stats(), ProtectionStats::default());
    // Clear on exit, missed at the last exit.
    let mut b = browser();
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    b.core.on_launch(Some(&saved), false).unwrap();
    assert_eq!(b.core.protection_stats(), ProtectionStats::default());
}

#[test]
fn an_exit_burn_the_engine_refuses_still_resets_the_counts() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_clears(caps(kind)));
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let t = open(&mut b, false);
    block(&mut b, t, 5);
    let plan = b.core.on_exit();
    assert!(!plan.website_data_cleared && !plan.save_session);
    assert_eq!(b.core.protection_stats(), ProtectionStats::default());
}

#[test]
fn a_burn_the_engine_refuses_keeps_the_counts() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_clears(caps(kind)));
    let t = open(&mut b, false);
    block(&mut b, t, 5);
    assert!(b.core.dispatch(Command::Burn).is_err());
    assert_eq!(b.core.protection_stats().blocked_total, 5);
}
