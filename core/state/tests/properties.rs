//! Property tests: engine events are untrusted and arrive in any order.

#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, LoadError, TabId};
use pb_state::{BrowserState, Command, MAX_TITLE_CHARS, sanitize_title};
use proptest::prelude::*;

/// Commands over a handful of tab ids, valid or not.
fn command() -> impl Strategy<Value = Command> {
    let tab = (1..=12u64).prop_map(TabId);
    prop_oneof![
        (any::<bool>(), any::<bool>()).prop_map(|(page, private)| Command::OpenTab {
            url: page.then(|| "https://a.test/".to_owned()),
            private,
        }),
        tab.clone().prop_map(Command::CloseTab),
        tab.clone().prop_map(Command::ActivateTab),
        tab.clone().prop_map(Command::DiscardTab),
        (tab.clone(), 0..15usize).prop_map(|(tab, to)| Command::MoveTab { tab, to }),
        (tab.clone(), any::<bool>())
            .prop_map(|(tab, pinned)| Command::SetTabPinned { tab, pinned }),
        tab.clone().prop_map(Command::DuplicateTab),
        tab.clone().prop_map(Command::CloseOtherTabs),
        tab.prop_map(Command::CloseTabsToRight),
        Just(Command::ReopenClosedTab),
        Just(Command::CloseAllPrivateTabs),
        Just(Command::DiscardBackgroundTabs),
    ]
}

fn event(tabs: u64) -> impl Strategy<Value = EngineEvent> {
    let tab = (1..=tabs + 1).prop_map(TabId);
    prop_oneof![
        tab.clone().prop_map(EngineEvent::LoadStarted),
        tab.clone().prop_map(EngineEvent::LoadFinished),
        (
            tab.clone(),
            prop_oneof![
                Just(LoadError::Offline),
                Just(LoadError::HostNotFound),
                Just(LoadError::InsecureConnection),
                Just(LoadError::Other),
            ]
        )
            .prop_map(|(tab, error)| EngineEvent::LoadFailed { tab, error }),
        (tab.clone(), any::<u8>())
            .prop_map(|(tab, percent)| EngineEvent::Progress { tab, percent }),
        (tab.clone(), ".{0,40}").prop_map(|(tab, url)| EngineEvent::UrlChanged { tab, url }),
        (tab.clone(), ".{0,40}").prop_map(|(tab, url)| EngineEvent::LoadingUrl { tab, url }),
        (tab.clone(), ".{0,400}").prop_map(|(tab, title)| EngineEvent::TitleChanged { tab, title }),
        (tab.clone(), any::<bool>(), any::<bool>()).prop_map(|(tab, b, f)| {
            EngineEvent::HistoryChanged {
                tab,
                can_go_back: b,
                can_go_forward: f,
            }
        }),
        (tab, any::<u32>()).prop_map(|(tab, count)| EngineEvent::RequestsBlocked { tab, count }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn titles_are_always_bounded_and_free_of_control_characters(raw in ".{0,2000}") {
        if let Some(t) = sanitize_title(&raw) {
            prop_assert!(t.chars().count() <= MAX_TITLE_CHARS);
            prop_assert!(!t.chars().any(char::is_control));
            prop_assert_eq!(t.trim(), t.as_str());
        }
    }

    /// Any sequence of events keeps tabs valid: progress at most 100, URLs
    /// only what the checker allowed, ids unchanged.
    #[test]
    fn any_event_sequence_keeps_tabs_valid(events in prop::collection::vec(event(3), 0..60)) {
        let mut s = BrowserState::default();
        for _ in 0..3 {
            s.apply(Command::OpenTab { url: None, private: false }).unwrap();
        }
        let ids: Vec<TabId> = s.tabs().iter().map(|t| t.id).collect();
        for e in events {
            s.apply_event(e, |u| u.starts_with("https://").then(|| u.to_owned()));
        }
        prop_assert_eq!(s.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), ids);
        for t in s.tabs() {
            prop_assert!(t.progress <= 100);
            // A tab showing an error page is never also loading.
            prop_assert!(!(t.loading && t.load_error.is_some()));
            if let Some(u) = &t.url {
                prop_assert!(u.starts_with("https://"));
            }
        }
    }

    /// Any sequence of commands keeps the strip valid: pinned tabs first,
    /// ids unique, focus on an open tab with a view, and a failed command
    /// changes nothing.
    #[test]
    fn any_command_sequence_keeps_the_tab_strip_valid(
        cmds in prop::collection::vec(command(), 0..80),
    ) {
        let mut s = BrowserState::default();
        for cmd in cmds {
            let before = s.clone();
            if s.apply(cmd).is_err() {
                prop_assert_eq!(&s, &before);
            }
            let tabs = s.tabs();
            let pinned = s.pinned_count();
            prop_assert!(tabs[pinned..].iter().all(|t| !t.pinned));
            let mut ids: Vec<u64> = tabs.iter().map(|t| t.id.0).collect();
            ids.sort_unstable();
            ids.dedup();
            prop_assert_eq!(ids.len(), tabs.len());
            match s.active_tab() {
                Some(t) => prop_assert!(!t.discarded),
                None => prop_assert!(tabs.is_empty()),
            }
        }
    }
}
