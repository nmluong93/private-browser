//! Simulated browsing: a scripted and a randomized walk through a small
//! simulated web, on every engine kind, checking that ads and trackers are
//! blocked, page content is not, and browser state stays consistent.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, Decision, Error, TabId};
use pb_ports::fakes::FakeEngine;
use proptest::prelude::*;
use support::{Browser, EngineKind, Kind, WEB, caps};

const KINDS: [EngineKind; 3] = support::ALL_KINDS;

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
fn every_engine_makes_the_same_decisions() {
    let per_request = Browser::with_filters(EngineKind::PerRequest);
    let webkit = Browser::with_filters(EngineKind::WebKit);
    let gecko = Browser::with_filters(EngineKind::Gecko);
    for page in WEB {
        for sub in page.subs {
            let want = per_request.decide(page.url, sub);
            for (name, other) in [("WebKit", &webkit), ("Gecko", &gecko)] {
                assert_eq!(
                    other.decide(page.url, sub),
                    want,
                    "{name}: {} on {}",
                    sub.url,
                    page.url
                );
            }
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
    /// Type a page's address (without scheme) or a search in the address bar.
    Type {
        tab: usize,
        page: usize,
        search: bool,
    },
    /// Close a tab (picked by position).
    Close { tab: usize },
    /// Focus a tab (picked by position).
    Focus { tab: usize },
    /// Back, if the tab can go back.
    Back { tab: usize },
    /// Forward, if the tab can go forward.
    Forward { tab: usize },
    /// Reload a tab.
    Reload { tab: usize },
    /// Stop a tab.
    Stop { tab: usize },
    /// Reopen the last closed tab, if any.
    Reopen,
    /// Leave private browsing.
    ClosePrivate,
    /// The OS reports memory pressure.
    MemoryPressure,
    /// Toggle shields for the site in a tab.
    ToggleShields { tab: usize },
    /// Erase everything.
    Burn,
}

fn action() -> impl Strategy<Value = Action> {
    let page = 0..WEB.len();
    let tab = 0..8usize;
    prop_oneof![
        3 => (page.clone(), any::<bool>()).prop_map(|(page, private)| Action::Open { page, private }),
        3 => (tab.clone(), page.clone()).prop_map(|(tab, page)| Action::Visit { tab, page }),
        2 => (tab.clone(), page, any::<bool>())
            .prop_map(|(tab, page, search)| Action::Type { tab, page, search }),
        2 => tab.clone().prop_map(|tab| Action::Close { tab }),
        1 => tab.clone().prop_map(|tab| Action::Focus { tab }),
        2 => tab.clone().prop_map(|tab| Action::Back { tab }),
        1 => tab.clone().prop_map(|tab| Action::Forward { tab }),
        1 => tab.clone().prop_map(|tab| Action::Reload { tab }),
        1 => tab.clone().prop_map(|tab| Action::Stop { tab }),
        1 => Just(Action::Reopen),
        1 => Just(Action::ClosePrivate),
        1 => Just(Action::MemoryPressure),
        1 => tab.prop_map(|tab| Action::ToggleShields { tab }),
        1 => Just(Action::Burn),
    ]
}

/// Perform one action the way a shell would: only offering what the UI
/// enables. Returns the result of the core call, if one was made.
fn perform(b: &mut Browser, a: &Action) -> Option<Result<(), Error>> {
    let snap = b.core.snapshot();
    let tab = |i: usize| snap.tabs().get(i).cloned();
    let cmd = match *a {
        Action::Open { page, private } => Command::OpenTab {
            url: Some(WEB[page].url.into()),
            private,
        },
        Action::Visit { tab: i, page } => Command::Navigate {
            tab: tab(i)?.id,
            url: WEB[page].url.into(),
        },
        Action::Type {
            tab: i,
            page,
            search,
        } => {
            let typed = if search {
                format!("find {page}")
            } else {
                WEB[page].url.trim_start_matches("https://").to_owned()
            };
            let id = tab(i).map(|t| t.id);
            return Some(b.core.submit_address_bar(&typed, id, false).map(drop));
        }
        Action::Close { tab: i } => Command::CloseTab(tab(i)?.id),
        Action::Focus { tab: i } => Command::ActivateTab(tab(i)?.id),
        Action::Back { tab: i } => {
            let t = tab(i).filter(|t| t.can_go_back)?;
            Command::GoBack(t.id)
        }
        Action::Forward { tab: i } => {
            let t = tab(i).filter(|t| t.can_go_forward)?;
            Command::GoForward(t.id)
        }
        Action::Reload { tab: i } => Command::Reload(tab(i)?.id),
        Action::Stop { tab: i } => Command::Stop(tab(i)?.id),
        Action::Reopen => {
            if !snap.can_reopen_closed_tab() {
                return None;
            }
            Command::ReopenClosedTab
        }
        Action::ClosePrivate => Command::CloseAllPrivateTabs,
        Action::Burn => Command::Burn,
        Action::MemoryPressure => return Some(b.core.on_memory_pressure().map(drop)),
        Action::ToggleShields { tab: i } => {
            let t = tab(i)?;
            let status = b.core.shields_status(t.id)?;
            if !status.can_toggle {
                return None;
            }
            return Some(b.core.set_site_shields(t.id, !status.enabled));
        }
    };
    Some(b.core.dispatch(cmd).map(drop))
}

const LIVE_TABS: usize = 3;

/// State and engine must agree after every action.
fn check_invariants(b: &Browser) -> Result<(), TestCaseError> {
    let snap = b.core.snapshot();
    let mut live: Vec<TabId> = snap
        .tabs()
        .iter()
        .filter(|t| !t.discarded)
        .map(|t| t.id)
        .collect();
    live.sort();
    prop_assert_eq!(
        &live,
        &b.engine.open_tabs(),
        "engine tabs differ from state"
    );
    match snap.active() {
        Some(a) => {
            let t = snap.tab(a);
            prop_assert!(t.is_some(), "active tab is not open");
            prop_assert!(t.is_some_and(|t| !t.discarded), "active tab has no view");
        }
        None => prop_assert!(snap.tabs().is_empty(), "tabs open but none active"),
    }
    for t in snap.tabs() {
        if let Some(url) = &t.url {
            prop_assert!(url.starts_with("https://"), "non-https url in state");
            prop_assert!(!url.contains("utm_") && !url.contains("fbclid"));
        }
        if let Some(engine_tab) = b.engine.tab(t.id) {
            prop_assert_eq!(
                t.url.as_deref(),
                engine_tab.url(),
                "url differs from engine"
            );
            prop_assert_eq!(t.can_go_back, engine_tab.can_go_back());
            prop_assert_eq!(t.can_go_forward, engine_tab.can_go_forward());
            prop_assert_eq!(engine_tab.private, t.private, "private flag differs");
        }
    }
    // Private tabs leave no trace in the saved session.
    let saved = String::from_utf8(b.core.export_session()).unwrap();
    for t in snap.tabs().iter().filter(|t| t.private) {
        if let Some(title) = &t.title {
            prop_assert!(
                !saved.contains(&format!("\"{title}\"")),
                "private title saved"
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn random_sessions_keep_state_and_engine_in_sync(
        kind in prop_oneof![
            Just(EngineKind::PerRequest),
            Just(EngineKind::WebKit),
            Just(EngineKind::Gecko)
        ],
        actions in prop::collection::vec(action(), 1..40),
    ) {
        let mut b = Browser::with_filters(kind);
        // Small, so random sessions hit the live-tab budget (ADR 0021).
        b.core.set_live_tab_limit(LIVE_TABS);
        for a in &actions {
            if let Some(result) = perform(&mut b, a) {
                prop_assert!(result.is_ok(), "{:?} failed: {:?}", a, result);
            }
            b.echo_engine_events();
            check_invariants(&b)?;
            let snap = b.core.snapshot();
            let live = snap.tabs().iter().filter(|t| !t.discarded && !t.private).count();
            prop_assert!(live <= LIVE_TABS, "{} live tabs over the budget", live);
            if matches!(a, Action::Burn) {
                let snap = b.core.snapshot();
                prop_assert!(snap.tabs().is_empty() && !snap.can_reopen_closed_tab());
            }
            // History only ever names pages open in normal tabs.
            let snap = b.core.snapshot();
            for u in b.core.take_history_updates() {
                prop_assert!(
                    snap.tabs()
                        .iter()
                        .any(|t| !t.private && t.url.as_deref() == Some(u.url.as_str())),
                    "history update not from a normal tab"
                );
            }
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
            if let Some(Err(_)) = perform(&mut b, a) {
                prop_assert_eq!(&b.core.snapshot(), &before, "failed command changed state");
            }
            b.echo_engine_events();
            check_invariants(&b)?;
        }
    }

    #[test]
    fn a_saved_session_restores_its_normal_tabs_loading_only_the_focused_one(
        actions in prop::collection::vec(action(), 1..30),
    ) {
        let kind = EngineKind::WebKit;
        let mut b = Browser::with_filters(kind);
        for a in &actions {
            let _ = perform(&mut b, a);
            b.echo_engine_events();
        }
        let saved = b.core.export_session();
        let before = b.core.snapshot();
        let expected: Vec<Option<String>> = before
            .tabs()
            .iter()
            .filter(|t| !t.private && t.url.is_some())
            .map(|t| t.url.clone())
            .collect();

        let mut fresh = Browser::with_filters(kind);
        let snap = fresh.core.restore_session(&saved).unwrap();
        let restored: Vec<Option<String>> = snap.tabs().iter().map(|t| t.url.clone()).collect();
        prop_assert_eq!(restored, expected);
        prop_assert!(snap.tabs().iter().all(|t| !t.private));
        // Only the focused tab has an engine view.
        let live: Vec<TabId> = snap.active().into_iter().collect();
        prop_assert_eq!(fresh.engine.open_tabs(), live);
        fresh.echo_engine_events();
        check_invariants(&fresh)?;
    }
}
