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

/// An engine whose `reload` fails, to break a command half way.
struct ReloadFails(std::sync::Arc<FakeEngine>);

impl pb_api::EnginePort for ReloadFails {
    fn capabilities(&self) -> pb_api::EngineCapabilities {
        self.0.capabilities()
    }
    fn open_tab(&self, id: TabId, private: bool) -> Result<(), pb_api::PortError> {
        self.0.open_tab(id, private)
    }
    fn close_tab(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.0.close_tab(id)
    }
    fn load_url(&self, id: TabId, url: &str) -> Result<(), pb_api::PortError> {
        self.0.load_url(id, url)
    }
    fn go_back(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.0.go_back(id)
    }
    fn go_forward(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.0.go_forward(id)
    }
    fn reload(&self, _: TabId) -> Result<(), pb_api::PortError> {
        Err(pb_api::PortError::Unsupported)
    }
    fn stop(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.0.stop(id)
    }
    fn apply_privacy(&self, s: pb_api::EnginePrivacy) -> Result<(), pb_api::PortError> {
        self.0.apply_privacy(s)
    }
    fn clear_website_data(&self) -> Result<(), pb_api::PortError> {
        self.0.clear_website_data()
    }
    fn clear_site_data(&self, site: &str) -> Result<(), pb_api::PortError> {
        self.0.clear_site_data(site)
    }
    fn find(&self, id: TabId, r: &pb_api::FindRequest) -> Result<(), pb_api::PortError> {
        self.0.find(id, r)
    }
    fn set_zoom(&self, id: TabId, percent: u16) -> Result<(), pb_api::PortError> {
        self.0.set_zoom(id, percent)
    }
    fn set_muted(&self, id: TabId, muted: bool) -> Result<(), pb_api::PortError> {
        self.0.set_muted(id, muted)
    }
    fn set_desktop_mode(&self, id: TabId, desktop: bool) -> Result<(), pb_api::PortError> {
        self.0.set_desktop_mode(id, desktop)
    }
}

#[test]
fn regression_a_failed_reload_switches_the_engine_back() {
    use std::sync::Arc;
    let kind = EngineKind::WebKit;
    let fake = Arc::new(FakeEngine::with_capabilities(caps(kind)));
    let target = Arc::new(pb_ports::fakes::SimulatedWebKitTarget::default());
    let mut core = pb_api::Core::new(
        Arc::new(ReloadFails(fake.clone())),
        target,
        pb_api::PrivacyPolicy::default(),
    )
    .unwrap();
    let t = core
        .dispatch(Command::OpenTab {
            url: Some("https://a.example/".into()),
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    assert!(
        core.dispatch(Command::SetDesktopMode {
            tab: t,
            desktop: true,
        })
        .is_err()
    );
    assert!(!core.snapshot().tab(t).unwrap().desktop_mode);
    assert!(!fake.tab(t).unwrap().desktop, "engine and state agree");
}
