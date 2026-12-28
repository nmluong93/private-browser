//! "Request desktop site" (ADR 0028).

#![allow(clippy::unwrap_used)]

use pb_ports::TabId;
use pb_state::{BrowserState, Command, Effect};

fn open(s: &mut BrowserState, url: Option<&str>) -> TabId {
    s.apply(Command::OpenTab {
        url: url.map(Into::into),
        private: false,
    })
    .unwrap();
    s.active().unwrap()
}

fn desktop(s: &mut BrowserState, tab: TabId, on: bool) -> Vec<Effect> {
    s.apply(Command::SetDesktopMode { tab, desktop: on })
        .unwrap()
}

fn tab(s: &BrowserState, id: TabId) -> &pb_state::Tab {
    s.tabs().iter().find(|t| t.id == id).unwrap()
}

#[test]
fn switching_mode_tells_the_engine_and_reloads_the_page() {
    let mut s = BrowserState::default();
    let t = open(&mut s, Some("https://a.test/"));
    assert_eq!(
        desktop(&mut s, t, true),
        [Effect::SetDesktopMode(t, true), Effect::Reload(t)]
    );
    assert!(tab(&s, t).desktop_mode);
    assert!(tab(&s, t).loading);
    assert!(desktop(&mut s, t, true).is_empty(), "no change, no reload");
    assert_eq!(
        desktop(&mut s, t, false),
        [Effect::SetDesktopMode(t, false), Effect::Reload(t)]
    );
}

#[test]
fn a_blank_tab_switches_without_reloading() {
    let mut s = BrowserState::default();
    let t = open(&mut s, None);
    assert_eq!(desktop(&mut s, t, true), [Effect::SetDesktopMode(t, true)]);
}

#[test]
fn the_mode_stays_across_pages_and_a_sleeping_tab_remembers_it() {
    let mut s = BrowserState::default();
    let t = open(&mut s, Some("https://a.test/"));
    open(&mut s, Some("https://b.test/"));
    s.apply(Command::DiscardTab(t)).unwrap();
    assert!(desktop(&mut s, t, true).is_empty());
    s.apply(Command::Navigate {
        tab: t,
        url: "https://c.test/".into(),
    })
    .unwrap();
    assert!(tab(&s, t).desktop_mode);
}

#[test]
fn a_duplicate_shows_the_page_the_same_way() {
    let mut s = BrowserState::default();
    let t = open(&mut s, Some("https://a.test/"));
    desktop(&mut s, t, true);
    s.apply(Command::DuplicateTab(t)).unwrap();
    let copy = s.active().unwrap();
    assert_ne!(copy, t);
    assert!(tab(&s, copy).desktop_mode);
}
