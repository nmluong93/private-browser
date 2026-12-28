//! Clear-on-exit and launch handling, end to end against fakes.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, HistoryRetention, LaunchPlan, PrivacyPolicy};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

fn browser(clear_on_exit: bool) -> Browser {
    let mut b = Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    );
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    b
}

fn open(b: &mut Browser, url: &str) {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap();
}

#[test]
fn by_default_exit_saves_the_session_and_launch_restores_it() {
    let mut b = browser(false);
    open(&mut b, "https://a.test/");
    let plan = b.core.on_exit();
    assert!(plan.save_session && !plan.clear_history);
    let saved = b.core.export_session();

    let mut next = browser(false);
    let (snap, plan) = next.core.on_launch(Some(&saved), false).unwrap();
    assert_eq!(
        plan,
        LaunchPlan {
            clear_history: false,
            save_settings: false,
            website_data_cleared: true,
            expire_history_older_than_ms: Some(90 * 24 * 60 * 60 * 1000),
            finish_burn: false,
        }
    );
    assert_eq!(snap.tabs().len(), 1);
    assert!(!next.engine.calls().contains(&EngineCall::ClearWebsiteData));
}

#[test]
fn clear_on_exit_burns_and_tells_the_shell_to_drop_its_files() {
    let mut b = browser(true);
    open(&mut b, "https://a.test/");
    let plan = b.core.on_exit();
    assert!(!plan.save_session && plan.clear_history);
    assert!(b.core.snapshot().tabs().is_empty());
    assert!(b.engine.calls().contains(&EngineCall::ClearWebsiteData));
}

#[test]
fn regression_a_missed_exit_is_burned_at_the_next_launch() {
    // The app was killed with clear-on-exit on: a session file and website
    // data are still there.
    let mut old = browser(false);
    open(&mut old, "https://secret.test/");
    let leftover = old.core.export_session();

    let mut b = browser(true);
    let (snap, plan) = b.core.on_launch(Some(&leftover), false).unwrap();
    assert!(snap.tabs().is_empty(), "nothing is restored");
    assert!(plan.clear_history);
    assert_eq!(plan.expire_history_older_than_ms, None);
    assert!(b.engine.calls().contains(&EngineCall::ClearWebsiteData));
}

#[test]
fn launch_asks_for_expiry_that_follows_the_retention_setting() {
    for (retention, days) in [
        (HistoryRetention::OneDay, Some(1)),
        (HistoryRetention::OneMonth, Some(30)),
        (HistoryRetention::Forever, None),
    ] {
        let mut b = browser(false);
        b.core
            .set_policy(PrivacyPolicy {
                history_retention: retention,
                ..PrivacyPolicy::default()
            })
            .unwrap();
        let want = days.map(|d: u64| d * 24 * 60 * 60 * 1000);
        assert_eq!(b.core.history_max_age_ms(), want);
        let (_, plan) = b.core.on_launch(None, false).unwrap();
        assert_eq!(plan.expire_history_older_than_ms, want);
    }
}

#[test]
fn regression_a_failed_website_data_clear_on_exit_still_drops_tabs_and_files() {
    let mut b = Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_failing_clears(caps(EngineKind::PerRequest)),
    );
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    for (url, private) in [
        ("https://closed.test/", false),
        ("https://a.test/", false),
        ("https://b.test/", true),
        ("https://c.test/", false),
    ] {
        b.core
            .dispatch(Command::OpenTab {
                url: Some(url.into()),
                private,
            })
            .unwrap();
    }
    let snap = b.core.snapshot();
    let ids: Vec<_> = snap.tabs().iter().map(|t| t.id).collect();
    b.core.dispatch(Command::CloseTab(ids[0])).unwrap();
    b.core.dispatch(Command::DiscardTab(ids[1])).unwrap();
    let loads_before = b.engine.calls().len();
    let plan = b.core.on_exit();
    // Files still go, tabs still close; the shell is told data may remain.
    assert!(plan.clear_history && !plan.save_session);
    assert!(!plan.website_data_cleared);
    let after = b.core.snapshot();
    assert!(after.tabs().is_empty());
    assert!(
        !after.can_reopen_closed_tab(),
        "closed tabs cannot come back"
    );
    assert!(
        !b.engine.calls()[loads_before..]
            .iter()
            .any(|c| matches!(c, EngineCall::Open { .. } | EngineCall::Load(..))),
        "nothing is woken or loaded while exiting"
    );
    let (_, launch) = b.core.on_launch(None, false).unwrap();
    assert!(launch.clear_history && !launch.website_data_cleared);
}
