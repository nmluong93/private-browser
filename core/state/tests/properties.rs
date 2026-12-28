//! Property tests: engine events are untrusted and arrive in any order.

#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, LoadError, TabId};
use pb_state::{BrowserState, Command, MAX_TITLE_CHARS, sanitize_title};
use proptest::prelude::*;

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
}
