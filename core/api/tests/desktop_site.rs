//! "Request desktop site" through the core and simulated engines (ADR 0028).

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, TabId};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, caps};

fn open(b: &mut Browser, url: &str) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap()
}

#[test]
fn the_engine_switches_mode_then_reloads_on_every_engine_kind() {
    for kind in [
        EngineKind::PerRequest,
        EngineKind::WebKit,
        EngineKind::Gecko,
    ] {
        let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
        let t = open(&mut b, "https://a.example/");
        b.core
            .dispatch(Command::SetDesktopMode {
                tab: t,
                desktop: true,
            })
            .unwrap();
        assert!(b.engine.tab(t).unwrap().desktop);
        assert!(
            b.engine
                .calls()
                .ends_with(&[EngineCall::SetDesktopMode(t, true), EngineCall::Reload(t)])
        );
    }
}

#[test]
fn a_woken_or_duplicated_tab_asks_for_desktop_pages_before_it_loads() {
    let kind = EngineKind::Gecko;
    let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
    let t = open(&mut b, "https://a.example/");
    b.core
        .dispatch(Command::SetDesktopMode {
            tab: t,
            desktop: true,
        })
        .unwrap();
    let copy = b
        .core
        .dispatch(Command::DuplicateTab(t))
        .unwrap()
        .active()
        .unwrap();
    open(&mut b, "https://b.example/");
    b.core.dispatch(Command::DiscardTab(t)).unwrap();
    b.core.dispatch(Command::ActivateTab(t)).unwrap();
    let calls = b.engine.calls();
    for id in [copy, t] {
        assert!(b.engine.tab(id).unwrap().desktop);
        let at = calls
            .iter()
            .rposition(|c| *c == EngineCall::Open { id, private: false })
            .unwrap();
        assert_eq!(calls[at + 1], EngineCall::SetDesktopMode(id, true));
        assert!(matches!(&calls[at + 2], EngineCall::Load(i, _) if *i == id));
    }
}
