//! Closing tabs nobody has used for a while (ADR 0024).

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, PrivacyPolicy, TabId, TabRetention};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

const DAY: u32 = 20_000;

fn browser(retention: TabRetention) -> Browser {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    b.core
        .set_policy(PrivacyPolicy {
            close_inactive_tabs: retention,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    b.core.set_stats_day(DAY);
    b
}

fn open(b: &mut Browser, n: usize, private: bool) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(format!("https://{n}.example/")),
            private,
        })
        .unwrap()
        .active()
        .unwrap()
}

fn ids(b: &Browser) -> Vec<TabId> {
    b.core.snapshot().tabs().iter().map(|t| t.id).collect()
}

#[test]
fn tabs_unused_for_the_chosen_time_close_in_one_undoable_batch() {
    let mut b = browser(TabRetention::OneWeek);
    open(&mut b, 0, false);
    open(&mut b, 1, false);
    open(&mut b, 2, false);
    // Tab 2 is shown when the day changes, so it is in use on day 5.
    b.core.set_stats_day(DAY + 5);
    let shown = open(&mut b, 3, false);
    b.core.set_stats_day(DAY + 7);
    let (_, n) = b.core.close_inactive_tabs().unwrap();
    assert_eq!(n, 2);
    let snap = b.core.snapshot();
    let urls: Vec<_> = snap.tabs().iter().map(|t| t.url.clone().unwrap()).collect();
    assert_eq!(urls, ["https://2.example/", "https://3.example/"]);
    assert_eq!(snap.active(), Some(shown));
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    assert_eq!(snap.tabs().len(), 4);
}

#[test]
fn switching_to_a_tab_or_leaving_it_counts_as_use() {
    let mut b = browser(TabRetention::OneDay);
    let a = open(&mut b, 0, false);
    let c = open(&mut b, 1, false);
    b.core.set_stats_day(DAY + 3);
    // `c` was shown until now: leaving it today counts as use.
    b.core.dispatch(Command::ActivateTab(a)).unwrap();
    b.core.set_stats_day(DAY + 3);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 0);
    assert_eq!(ids(&b), [a, c]);
}

#[test]
fn pinned_private_and_active_tabs_are_never_closed() {
    let mut b = browser(TabRetention::OneDay);
    let pinned = open(&mut b, 0, false);
    b.core
        .dispatch(Command::SetTabPinned {
            tab: pinned,
            pinned: true,
        })
        .unwrap();
    let private = open(&mut b, 1, true);
    let shown = open(&mut b, 2, false);
    b.core.set_stats_day(DAY + 30);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 0);
    assert_eq!(ids(&b), [pinned, private, shown]);
}

#[test]
fn nothing_closes_when_the_setting_is_off_or_the_day_is_unknown() {
    let mut b = browser(TabRetention::Never);
    open(&mut b, 0, false);
    open(&mut b, 1, false);
    b.core.set_stats_day(DAY + 365);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 0);

    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    b.core
        .set_policy(PrivacyPolicy {
            close_inactive_tabs: TabRetention::OneDay,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    open(&mut b, 0, false);
    open(&mut b, 1, false);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 0, "day never set");
    // Tabs used before the day was known count as used on that day.
    b.core.set_stats_day(DAY);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 0);
    b.core.set_stats_day(DAY + 1);
    assert_eq!(b.core.close_inactive_tabs().unwrap().1, 1);
}

#[test]
fn last_use_survives_a_restart_and_older_sessions_start_today() {
    let mut b = browser(TabRetention::OneWeek);
    open(&mut b, 0, false);
    open(&mut b, 1, false);
    // Tab 1 is shown, so it is in use on day 6; tab 0 last on day 0.
    b.core.set_stats_day(DAY + 6);
    let saved = b.core.export_session();

    let mut next = browser(TabRetention::OneWeek);
    next.core.set_stats_day(DAY + 8);
    next.core.on_launch(Some(&saved), false).unwrap();
    let (snap, n) = next.core.close_inactive_tabs().unwrap();
    assert_eq!(n, 1);
    assert_eq!(snap.tabs()[0].url.as_deref(), Some("https://1.example/"));

    // A session without days: every tab counts as used at restore.
    let mut old = browser(TabRetention::OneDay);
    old.core.set_stats_day(DAY + 100);
    old.core
        .on_launch(
            Some(br#"{"version":1,"active":1,"tabs":[{"url":"https://a.example/"},{"url":"https://b.example/"}]}"#),
            false,
        )
        .unwrap();
    assert_eq!(old.core.close_inactive_tabs().unwrap().1, 0);
}

#[test]
fn a_bad_saved_day_is_rejected_like_any_bad_session() {
    let mut b = browser(TabRetention::OneDay);
    for used in [r#""x""#, "-1", "5000000000"] {
        let session = format!(
            r#"{{"version":1,"active":0,"tabs":[{{"url":"https://a.example/","used":{used}}}]}}"#
        );
        assert!(
            b.core.restore_session(session.as_bytes()).is_err(),
            "{used}"
        );
    }
}

#[test]
fn the_setting_round_trips_through_settings_files_and_defaults_off() {
    let b = browser(TabRetention::OneMonth);
    let bytes = b.core.export_settings();
    let s = pb_api::Settings::from_bytes(&bytes).unwrap();
    assert_eq!(s.policy.close_inactive_tabs, TabRetention::OneMonth);
    assert_eq!(
        PrivacyPolicy::default().close_inactive_tabs,
        TabRetention::Never
    );
    let old = br#"{"version":1,"privacy":{}}"#;
    assert_eq!(
        pb_api::Settings::from_bytes(old)
            .unwrap()
            .policy
            .close_inactive_tabs,
        TabRetention::Never
    );
    assert!(
        pb_api::Settings::from_bytes(br#"{"version":1,"privacy":{"close_inactive_tabs":"2d"}}"#)
            .is_err()
    );
    // Not a privacy setting: turning it on or off never weakens privacy.
    let on = PrivacyPolicy {
        close_inactive_tabs: TabRetention::OneDay,
        ..PrivacyPolicy::default()
    };
    assert!(!PrivacyPolicy::default().is_weaker_than(&on));
    assert!(!on.is_weaker_than(&PrivacyPolicy::default()));
}

#[test]
fn a_large_clean_up_closes_only_what_one_undo_brings_back_oldest_first() {
    let mut b = browser(TabRetention::OneDay);
    let n = pb_api::MAX_CLOSED_TABS + 10;
    for i in 0..n {
        open(&mut b, i, false);
    }
    let shown = open(&mut b, 999, false);
    b.core.set_stats_day(DAY + 5);
    let (snap, closed) = b.core.close_inactive_tabs().unwrap();
    assert_eq!(closed, pb_api::MAX_CLOSED_TABS);
    assert_eq!(snap.tabs().len(), 11);
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    assert_eq!(snap.tabs().len(), n + 1, "the whole batch comes back");
    assert!(snap.tab(shown).is_some());
    // The rest go on the next call; the tabs the user brought back
    // count as used today.
    let (_, closed) = b.core.close_inactive_tabs().unwrap();
    assert_eq!(closed, 10);
    let (_, closed) = b.core.close_inactive_tabs().unwrap();
    assert_eq!(closed, 0);
}

#[test]
fn closing_the_last_private_tabs_together_ends_the_private_session() {
    use pb_api::{EngineEvent, LoadError};
    let mut b = browser(TabRetention::Never);
    let normal = open(&mut b, 0, false);
    let p1 = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("http://old.example/".into()),
            private: true,
        })
        .unwrap()
        .active()
        .unwrap();
    b.core.handle_engine_event(EngineEvent::LoadStarted(p1));
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab: p1,
        error: LoadError::ConnectionFailed,
    });
    b.core.continue_over_http(p1).unwrap();
    let p2 = open(&mut b, 2, true);
    b.core.dispatch(Command::ActivateTab(normal)).unwrap();
    b.core.dispatch(Command::CloseTabs(vec![p1, p2])).unwrap();
    // The session's plain-HTTP allowance ended with it.
    let snap = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("http://old.example/".into()),
            private: true,
        })
        .unwrap();
    let t = snap.active().unwrap();
    assert_eq!(b.engine.tab(t).unwrap().url(), Some("https://old.example/"));
}

#[test]
fn saved_days_follow_their_tabs_past_skipped_entries_and_open_tabs() {
    let mut b = browser(TabRetention::OneWeek);
    open(&mut b, 100, false);
    b.core.set_stats_day(DAY + 10);
    let session = format!(
        r#"{{"version":1,"active":3,"tabs":[
            {{"url":"https://pinned.example/","pinned":true,"used":{old}}},
            {{"url":"javascript:alert(1)","used":{new}}},
            {{"url":"https://old.example/","used":{old}}},
            {{"url":"https://new.example/","used":{new}}}]}}"#,
        old = DAY,
        new = DAY + 9
    );
    b.core.restore_session(session.as_bytes()).unwrap();
    let (snap, n) = b.core.close_inactive_tabs().unwrap();
    assert_eq!(n, 1);
    let urls: Vec<_> = snap.tabs().iter().map(|t| t.url.clone().unwrap()).collect();
    assert!(
        !urls.contains(&"https://old.example/".to_owned()),
        "{urls:?}"
    );
    assert!(urls.contains(&"https://pinned.example/".to_owned()));
    assert!(urls.contains(&"https://new.example/".to_owned()));
}

#[test]
fn tabs_last_used_the_same_day_close_in_a_fixed_order() {
    let mut b = browser(TabRetention::OneDay);
    let n = pb_api::MAX_CLOSED_TABS + 10;
    let opened: Vec<TabId> = (0..n).map(|i| open(&mut b, i, false)).collect();
    open(&mut b, 999, false);
    b.core.set_stats_day(DAY + 5);
    let (snap, _) = b.core.close_inactive_tabs().unwrap();
    let left: Vec<TabId> = ids(&b).into_iter().filter(|t| opened.contains(t)).collect();
    assert_eq!(snap.tabs().len(), 11);
    // Same day: the lower ids (opened first) close first.
    assert_eq!(left, opened[pb_api::MAX_CLOSED_TABS..]);
}
