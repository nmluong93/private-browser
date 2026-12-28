//! Sound in tabs through the core and a simulated engine (ADR 0027).

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, TabId};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::WebKit;
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

fn open(b: &mut Browser, url: &str) -> TabId {
    let tab = b
        .core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    tab
}

#[test]
fn muting_reaches_the_engine_and_a_woken_view_is_muted_again() {
    let mut b = browser();
    let t = open(&mut b, "https://a.example/");
    b.core
        .dispatch(Command::SetTabMuted {
            tab: t,
            muted: true,
        })
        .unwrap();
    assert!(b.engine.tab(t).unwrap().muted);
    open(&mut b, "https://b.example/");
    b.core.dispatch(Command::DiscardTab(t)).unwrap();
    b.core.dispatch(Command::ActivateTab(t)).unwrap();
    assert!(b.engine.tab(t).unwrap().muted, "the new view is muted");
    assert!(b.core.snapshot().tab(t).unwrap().muted);
}

#[test]
fn the_live_tab_budget_spares_tabs_playing_sound() {
    let mut b = browser();
    b.core.set_live_tab_limit(2);
    let music = open(&mut b, "https://music.example/");
    b.core.handle_engine_event(EngineEvent::AudioChanged {
        tab: music,
        playing: true,
    });
    for i in 0..4 {
        open(&mut b, &format!("https://{i}.example/"));
    }
    let snap = b.core.snapshot();
    assert!(
        !snap.tab(music).unwrap().discarded,
        "the music keeps playing"
    );
    assert!(snap.tabs().iter().filter(|t| t.discarded).count() >= 2);
}
