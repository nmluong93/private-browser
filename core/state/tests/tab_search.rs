//! Finding open tabs by title or address, for the tab switcher's search
//! and the address bar's "switch to tab" rows.

#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, TabId};
use pb_state::{BrowserState, Command, MAX_TAB_QUERY_BYTES};

fn open(s: &mut BrowserState, url: &str, title: &str, private: bool) -> TabId {
    s.apply(Command::OpenTab {
        url: Some(url.into()),
        private,
    })
    .unwrap();
    let tab = s.active().unwrap();
    s.apply_event(
        EngineEvent::TitleChanged {
            tab,
            title: title.into(),
        },
        |u| Some(u.to_owned()),
    );
    tab
}

fn browser() -> (BrowserState, [TabId; 4]) {
    let mut s = BrowserState::default();
    let a = open(&mut s, "https://news.example/today", "Morning News", false);
    let b = open(&mut s, "https://mail.example/inbox", "Inbox (3)", false);
    let c = open(&mut s, "https://news.example/private", "Secret News", true);
    let d = open(&mut s, "https://shop.example/", "Café Menu", false);
    (s, [a, b, c, d])
}

#[test]
fn search_matches_title_or_address_ignoring_case_in_tab_order() {
    let (s, [a, b, c, _]) = browser();
    assert_eq!(s.find_tabs("NEWS", None, 10), [a, c]);
    assert_eq!(s.find_tabs("mail.example", None, 10), [b]);
    assert_eq!(s.find_tabs("  inbox ", None, 10), [b]);
    assert!(s.find_tabs("nothing", None, 10).is_empty());
}

#[test]
fn search_keeps_private_and_normal_tabs_apart_when_asked() {
    let (s, [a, _, c, _]) = browser();
    assert_eq!(s.find_tabs("news", Some(false), 10), [a]);
    assert_eq!(s.find_tabs("news", Some(true), 10), [c]);
}

#[test]
fn search_handles_non_ascii_titles() {
    let (s, [.., d]) = browser();
    assert_eq!(s.find_tabs("CAFÉ", None, 10), [d]);
    assert_eq!(s.find_tabs("é m", None, 10), [d]);
    assert!(s.find_tabs("cafés", None, 10).is_empty());
}

#[test]
fn search_is_bounded() {
    let (s, [a, ..]) = browser();
    assert_eq!(s.find_tabs("example", None, 1), [a]);
    assert!(s.find_tabs("example", None, 0).is_empty());
    assert!(s.find_tabs("", None, 10).is_empty());
    let long = "e".repeat(MAX_TAB_QUERY_BYTES + 1);
    assert!(s.find_tabs(&long, None, 10).is_empty());
}
