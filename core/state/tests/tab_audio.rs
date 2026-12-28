//! Sound in tabs (ADR 0027): which tabs play sound, muting, and sparing
//! tabs that play sound from discarding.

#![allow(clippy::unwrap_used)]

use pb_ports::{EngineEvent, TabId};
use pb_state::{BrowserState, Command, Effect, MAX_AUDIBLE_SPARED};

fn open(s: &mut BrowserState, url: &str) -> TabId {
    s.apply(Command::OpenTab {
        url: Some(url.into()),
        private: false,
    })
    .unwrap();
    s.active().unwrap()
}

fn audio(s: &mut BrowserState, tab: TabId, playing: bool) -> bool {
    s.apply_event(EngineEvent::AudioChanged { tab, playing }, |u| {
        Some(u.to_owned())
    })
}

fn tab(s: &BrowserState, id: TabId) -> &pb_state::Tab {
    s.tabs().iter().find(|t| t.id == id).unwrap()
}

#[test]
fn the_engine_reports_sound_and_repeats_change_nothing() {
    let mut s = BrowserState::default();
    let t = open(&mut s, "https://a.test/");
    assert!(audio(&mut s, t, true));
    assert!(tab(&s, t).playing_audio);
    assert!(!audio(&mut s, t, true));
    assert!(audio(&mut s, t, false));
    assert!(!tab(&s, t).playing_audio);
}

#[test]
fn muting_asks_the_engine_once_and_stays_across_pages() {
    let mut s = BrowserState::default();
    let t = open(&mut s, "https://a.test/");
    assert_eq!(
        s.apply(Command::SetTabMuted {
            tab: t,
            muted: true
        })
        .unwrap(),
        [Effect::SetMuted(t, true)]
    );
    assert!(
        s.apply(Command::SetTabMuted {
            tab: t,
            muted: true
        })
        .unwrap()
        .is_empty()
    );
    s.apply(Command::Navigate {
        tab: t,
        url: "https://b.test/".into(),
    })
    .unwrap();
    assert!(tab(&s, t).muted);
    assert_eq!(
        s.apply(Command::SetTabMuted {
            tab: t,
            muted: false
        })
        .unwrap(),
        [Effect::SetMuted(t, false)]
    );
}

#[test]
fn a_tab_without_a_view_only_remembers_the_choice() {
    let mut s = BrowserState::default();
    let t = open(&mut s, "https://a.test/");
    open(&mut s, "https://b.test/");
    s.apply(Command::DiscardTab(t)).unwrap();
    assert!(
        s.apply(Command::SetTabMuted {
            tab: t,
            muted: true
        })
        .unwrap()
        .is_empty()
    );
    assert!(tab(&s, t).muted);
}

#[test]
fn tabs_playing_sound_are_not_discarded_under_memory_pressure() {
    let mut s = BrowserState::default();
    let music = open(&mut s, "https://music.test/");
    let quiet = open(&mut s, "https://quiet.test/");
    open(&mut s, "https://front.test/");
    audio(&mut s, music, true);
    s.apply(Command::DiscardBackgroundTabs).unwrap();
    assert!(!tab(&s, music).discarded);
    assert!(tab(&s, quiet).discarded);
}

#[test]
fn only_a_few_audible_unmuted_tabs_are_spared() {
    let mut s = BrowserState::default();
    let n = MAX_AUDIBLE_SPARED + 2;
    let tabs: Vec<TabId> = (0..n)
        .map(|i| open(&mut s, &format!("https://{i}.test/")))
        .collect();
    open(&mut s, "https://front.test/");
    for &t in &tabs {
        audio(&mut s, t, true);
    }
    // A muted tab makes no sound to cut.
    s.apply(Command::SetTabMuted {
        tab: tabs[0],
        muted: true,
    })
    .unwrap();
    s.apply(Command::DiscardBackgroundTabs).unwrap();
    let live = tabs.iter().filter(|&&t| !tab(&s, t).discarded).count();
    assert_eq!(live, MAX_AUDIBLE_SPARED);
    assert!(tab(&s, tabs[0]).discarded);
}

#[test]
fn discarding_a_tab_ends_its_sound_but_keeps_it_muted() {
    let mut s = BrowserState::default();
    let t = open(&mut s, "https://a.test/");
    open(&mut s, "https://b.test/");
    audio(&mut s, t, true);
    s.apply(Command::SetTabMuted {
        tab: t,
        muted: true,
    })
    .unwrap();
    s.apply(Command::DiscardTab(t)).unwrap();
    assert!(!tab(&s, t).playing_audio);
    assert!(tab(&s, t).muted);
}
