//! Find in page (ADR 0025): the search lives in the tab's state and the
//! engine is asked to highlight matches.

#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, FindRequest, TabId};
use pb_state::{BrowserState, Command, Effect, MAX_FIND_QUERY_CHARS};

fn with_tab() -> (BrowserState, TabId) {
    let mut s = BrowserState::default();
    s.apply(Command::OpenTab {
        url: Some("https://a.example/".into()),
        private: false,
    })
    .unwrap();
    let tab = s.active().unwrap();
    (s, tab)
}

fn find(s: &mut BrowserState, tab: TabId, query: &str) -> Vec<Effect> {
    s.apply(Command::FindInPage {
        tab,
        query: query.into(),
    })
    .unwrap()
}

fn result(s: &mut BrowserState, tab: TabId, current: u32, total: u32) -> bool {
    s.apply_event(
        EngineEvent::FindResult {
            tab,
            current,
            total,
        },
        |u| Some(u.to_owned()),
    )
}

fn tab_find(s: &BrowserState, tab: TabId) -> Option<(String, u32, u32)> {
    let t = s.tabs().iter().find(|t| t.id == tab).unwrap();
    t.find
        .as_ref()
        .map(|f| (f.query.clone(), f.current, f.total))
}

#[test]
fn starting_a_search_asks_the_engine_and_shows_no_matches_yet() {
    let (mut s, tab) = with_tab();
    let effects = find(&mut s, tab, "privacy");
    assert_eq!(
        effects,
        [Effect::Find(tab, FindRequest::Start("privacy".into()))]
    );
    assert_eq!(tab_find(&s, tab), Some(("privacy".into(), 0, 0)));
}

#[test]
fn the_engine_reports_matches_and_the_current_one_never_passes_the_total() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "a");
    assert!(result(&mut s, tab, 1, 5));
    assert_eq!(tab_find(&s, tab), Some(("a".into(), 1, 5)));
    assert!(
        !result(&mut s, tab, 1, 5),
        "unchanged result is not a change"
    );
    assert!(result(&mut s, tab, 9, 3));
    assert_eq!(tab_find(&s, tab), Some(("a".into(), 3, 3)));
}

#[test]
fn a_result_without_a_search_is_ignored() {
    let (mut s, tab) = with_tab();
    assert!(!result(&mut s, tab, 1, 2));
    assert_eq!(tab_find(&s, tab), None);
}

#[test]
fn next_and_previous_step_only_while_searching() {
    let (mut s, tab) = with_tab();
    assert!(s.apply(Command::FindNext(tab)).unwrap().is_empty());
    assert!(s.apply(Command::FindPrevious(tab)).unwrap().is_empty());
    find(&mut s, tab, "a");
    assert_eq!(
        s.apply(Command::FindNext(tab)).unwrap(),
        [Effect::Find(tab, FindRequest::Next)]
    );
    assert_eq!(
        s.apply(Command::FindPrevious(tab)).unwrap(),
        [Effect::Find(tab, FindRequest::Previous)]
    );
}

#[test]
fn stopping_or_an_empty_query_ends_the_search() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "a");
    assert_eq!(
        s.apply(Command::StopFinding(tab)).unwrap(),
        [Effect::Find(tab, FindRequest::Stop)]
    );
    assert_eq!(tab_find(&s, tab), None);
    find(&mut s, tab, "a");
    assert_eq!(
        find(&mut s, tab, ""),
        [Effect::Find(tab, FindRequest::Stop)]
    );
    assert_eq!(tab_find(&s, tab), None);
}

#[test]
fn the_same_query_again_does_not_restart_the_search() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "a");
    result(&mut s, tab, 2, 4);
    assert!(find(&mut s, tab, "a").is_empty());
    assert_eq!(tab_find(&s, tab), Some(("a".into(), 2, 4)));
    assert_eq!(
        find(&mut s, tab, "ab"),
        [Effect::Find(tab, FindRequest::Start("ab".into()))]
    );
    assert_eq!(tab_find(&s, tab), Some(("ab".into(), 0, 0)));
}

#[test]
fn a_long_query_is_cut_on_a_character_boundary() {
    let (mut s, tab) = with_tab();
    let long = "é".repeat(MAX_FIND_QUERY_CHARS + 10);
    let effects = find(&mut s, tab, &long);
    let Effect::Find(_, FindRequest::Start(q)) = &effects[0] else {
        panic!("expected a start");
    };
    assert_eq!(q.chars().count(), MAX_FIND_QUERY_CHARS);
}

#[test]
fn a_new_page_ends_the_search() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "a");
    assert!(s.apply_event(EngineEvent::LoadStarted(tab), |u| Some(u.to_owned())));
    assert_eq!(tab_find(&s, tab), None);
}

#[test]
fn a_discarded_tab_has_no_page_to_search() {
    let (mut s, tab) = with_tab();
    s.apply(Command::OpenTab {
        url: None,
        private: false,
    })
    .unwrap();
    find(&mut s, tab, "a");
    s.apply(Command::DiscardTab(tab)).unwrap();
    assert_eq!(tab_find(&s, tab), None, "discarding ends the search");
    assert!(find(&mut s, tab, "a").is_empty());
    assert!(s.apply(Command::FindNext(tab)).unwrap().is_empty());
    assert!(s.apply(Command::StopFinding(tab)).unwrap().is_empty());
}

#[test]
fn regression_stop_finding_clears_highlights_after_an_abandoned_load() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "a");
    s.apply(Command::Navigate {
        tab,
        url: "https://b.example/".into(),
    })
    .unwrap();
    s.apply(Command::Stop(tab)).unwrap();
    assert_eq!(tab_find(&s, tab), None);
    // The old page may still show highlights: Stop must reach the engine.
    assert_eq!(
        s.apply(Command::StopFinding(tab)).unwrap(),
        [Effect::Find(tab, FindRequest::Stop)]
    );
}

#[test]
fn unknown_tabs_are_an_error() {
    let mut s = BrowserState::default();
    assert!(
        s.apply(Command::FindInPage {
            tab: TabId(9),
            query: "a".into()
        })
        .is_err()
    );
    assert!(s.apply(Command::FindNext(TabId(9))).is_err());
}

#[test]
fn debug_output_hides_the_query() {
    let (mut s, tab) = with_tab();
    find(&mut s, tab, "secret words");
    let shown = format!(
        "{:?} {:?} {:?}",
        s,
        Command::FindInPage {
            tab,
            query: "secret words".into()
        },
        Effect::Find(tab, FindRequest::Start("secret words".into()))
    );
    assert!(!shown.contains("secret"), "{shown}");
}
