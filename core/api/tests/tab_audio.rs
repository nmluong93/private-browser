//! Sound in tabs through the core and a simulated engine (ADR 0027).

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, Error, PortError, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::Gecko;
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
    // Muted right after the view opens, before its page loads.
    let calls = b.engine.calls();
    let open_at = calls
        .iter()
        .rposition(|c| {
            *c == EngineCall::Open {
                id: t,
                private: false,
            }
        })
        .unwrap();
    assert_eq!(calls[open_at + 1], EngineCall::SetMuted(t, true));
    assert!(matches!(calls[open_at + 2], EngineCall::Load(id, _) if id == t));
}

#[test]
fn an_engine_without_tab_audio_refuses_to_mute() {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let t = open(&mut b, "https://a.example/");
    assert!(matches!(
        b.core.dispatch(Command::SetTabMuted {
            tab: t,
            muted: true
        }),
        Err(Error::Port(PortError::Unsupported))
    ));
    assert!(!b.core.snapshot().tab(t).unwrap().muted);
    // Even a tab without a view cannot be marked muted.
    open(&mut b, "https://b.example/");
    b.core.dispatch(Command::DiscardTab(t)).unwrap();
    assert!(
        b.core
            .dispatch(Command::SetTabMuted {
                tab: t,
                muted: true
            })
            .is_err()
    );
}

#[test]
fn a_muted_tab_playing_sound_is_not_spared() {
    let mut b = browser();
    b.core.set_live_tab_limit(1);
    let t = open(&mut b, "https://music.example/");
    b.core.handle_engine_event(EngineEvent::AudioChanged {
        tab: t,
        playing: true,
    });
    b.core
        .dispatch(Command::SetTabMuted {
            tab: t,
            muted: true,
        })
        .unwrap();
    open(&mut b, "https://b.example/");
    assert!(b.core.snapshot().tab(t).unwrap().discarded);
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

#[test]
fn the_budget_spares_the_four_most_recent_audible_background_tabs() {
    let mut b = browser();
    let mut audible = Vec::new();
    for i in 0..5 {
        let t = open(&mut b, &format!("https://{i}.example/"));
        b.core.handle_engine_event(EngineEvent::AudioChanged {
            tab: t,
            playing: true,
        });
        audible.push(t);
    }
    let front = open(&mut b, "https://front.example/");
    b.core.handle_engine_event(EngineEvent::AudioChanged {
        tab: front,
        playing: true,
    });
    b.core.set_live_tab_limit(1);
    let snap = b.core.snapshot();
    let live: Vec<TabId> = audible
        .iter()
        .copied()
        .filter(|&t| !snap.tab(t).unwrap().discarded)
        .collect();
    // The active tab does not use up a slot; the oldest one sleeps.
    assert_eq!(live, audible[1..]);
    assert!(!snap.tab(front).unwrap().discarded);
}
