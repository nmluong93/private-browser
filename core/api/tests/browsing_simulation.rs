//! Simulated browsing: a scripted and a randomized walk through a small
//! simulated web, on every engine kind, checking that ads and trackers are
//! blocked, page content is not, and browser state stays consistent.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, Decision, TabId};
use pb_ports::fakes::FakeEngine;
use proptest::prelude::*;
use support::{Browser, EngineKind, Kind, WEB, caps};

const KINDS: [EngineKind; 2] = [EngineKind::PerRequest, EngineKind::WebKit];

/// Load every page and check each request against its expected kind.
#[test]
fn every_engine_blocks_all_unwanted_requests_and_no_content() {
    for kind in KINDS {
        let mut b = Browser::with_filters(kind);
        let mut failures = Vec::new();
        for page in WEB {
            let snap = b
                .core
                .dispatch(Command::OpenTab {
                    url: Some(page.url.into()),
                    private: false,
                })
                .unwrap();
            let loaded = snap.tabs().last().unwrap().url.clone().unwrap();
            for sub in page.subs {
                let want = match sub.kind {
                    Kind::Content => Decision::Allow,
                    Kind::Unwanted => Decision::Block,
                };
                let got = b.decide(&loaded, sub);
                if got != want {
                    failures.push(format!("{kind:?} on {loaded}: {} -> {got:?}", sub.url));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}

#[test]
fn per_request_and_webkit_engines_make_the_same_decisions() {
    let gecko = Browser::with_filters(EngineKind::PerRequest);
    let webkit = Browser::with_filters(EngineKind::WebKit);
    for page in WEB {
        for sub in page.subs {
            assert_eq!(
                gecko.decide(page.url, sub),
                webkit.decide(page.url, sub),
                "{} on {}",
                sub.url,
                page.url
            );
        }
    }
}

#[test]
fn pages_load_with_tracking_parameters_removed() {
    let mut b = Browser::with_filters(EngineKind::WebKit);
    for page in WEB {
        let snap = b
            .core
            .dispatch(Command::OpenTab {
                url: Some(page.url.into()),
                private: false,
            })
            .unwrap();
        let url = snap.tabs().last().unwrap().url.clone().unwrap();
        assert!(!url.contains("utm_") && !url.contains("fbclid"), "{url}");
    }
}

#[test]
fn nothing_is_blocked_before_rules_are_installed() {
    let b = Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    );
    for page in WEB {
        for sub in page.subs {
            assert_eq!(b.decide(page.url, sub), Decision::Allow);
        }
    }
}

/// One user action in a random session.
#[derive(Debug, Clone)]
enum Action {
    /// Open a page in a new tab.
    Open { page: usize, private: bool },
    /// Load a page in an existing tab (picked by position).
    Visit { tab: usize, page: usize },
    /// Close a tab (picked by position).
    Close { tab: usize },
    /// Focus a tab (picked by position).
    Focus { tab: usize },
}

fn action() -> impl Strategy<Value = Action> {
    let page = 0..WEB.len();
    prop_oneof![
        3 => (page.clone(), any::<bool>()).prop_map(|(page, private)| Action::Open { page, private }),
        3 => (0..8usize, page).prop_map(|(tab, page)| Action::Visit { tab, page }),
        2 => (0..8usize).prop_map(|tab| Action::Close { tab }),
        1 => (0..8usize).prop_map(|tab| Action::Focus { tab }),
    ]
}

fn command(b: &Browser, a: &Action) -> Option<Command> {
    let snap = b.core.snapshot();
    let tab = |i: usize| -> Option<TabId> { snap.tabs().get(i).map(|t| t.id) };
    Some(match *a {
        Action::Open { page, private } => Command::OpenTab {
            url: Some(WEB[page].url.into()),
            private,
        },
        Action::Visit { tab: i, page } => Command::Navigate {
            tab: tab(i)?,
            url: WEB[page].url.into(),
        },
        Action::Close { tab: i } => Command::CloseTab(tab(i)?),
        Action::Focus { tab: i } => Command::ActivateTab(tab(i)?),
    })
}

/// State and engine must agree after every action.
fn check_invariants(b: &Browser) -> Result<(), TestCaseError> {
    let snap = b.core.snapshot();
    let mut ids: Vec<TabId> = snap.tabs().iter().map(|t| t.id).collect();
    ids.sort();
    prop_assert_eq!(&ids, &b.engine.open_tabs(), "engine tabs differ from state");
    match snap.active() {
        Some(a) => prop_assert!(ids.contains(&a), "active tab is not open"),
        None => prop_assert!(ids.is_empty(), "tabs open but none active"),
    }
    for t in snap.tabs() {
        if let Some(url) = &t.url {
            prop_assert!(url.starts_with("https://"), "non-https url in state");
            prop_assert!(!url.contains("utm_") && !url.contains("fbclid"));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn random_sessions_keep_state_and_engine_in_sync(
        kind in prop_oneof![Just(EngineKind::PerRequest), Just(EngineKind::WebKit)],
        actions in prop::collection::vec(action(), 1..40),
    ) {
        let mut b = Browser::with_filters(kind);
        for a in &actions {
            if let Some(cmd) = command(&b, a) {
                b.core.dispatch(cmd).unwrap();
            }
            check_invariants(&b)?;
        }
    }

    #[test]
    fn engine_failures_never_leave_state_and_engine_out_of_sync(
        actions in prop::collection::vec(action(), 1..40),
    ) {
        let kind = EngineKind::PerRequest;
        let mut b = Browser::new(kind, FakeEngine::with_failing_loads(caps(kind)));
        for a in &actions {
            let before = b.core.snapshot();
            if let Some(cmd) = command(&b, a)
                && b.core.dispatch(cmd).is_err()
            {
                prop_assert_eq!(&b.core.snapshot(), &before, "failed command changed state");
            }
            check_invariants(&b)?;
        }
    }
}
