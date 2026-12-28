//! Page zoom per site (ADR 0026), through the core and a simulated engine.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{Command, EngineEvent, Error, Settings, TabId};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::WebKit;
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

fn open(b: &mut Browser, url: &str, private: bool) -> TabId {
    b.core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap()
        .active()
        .unwrap()
}

fn view_zoom(b: &Browser, tab: TabId) -> u16 {
    b.engine.tab(tab).and_then(|t| t.zoom).unwrap_or(100)
}

#[test]
fn zooming_steps_through_levels_and_every_tab_on_the_site_follows() {
    let mut b = browser();
    let a1 = open(&mut b, "https://www.a.example/1", false);
    let a2 = open(&mut b, "https://a.example/2", false);
    let other = open(&mut b, "https://b.example/", false);
    assert_eq!(b.core.zoom_in(a1).unwrap(), 110);
    assert_eq!(b.core.zoom_in(a1).unwrap(), 125);
    assert_eq!(b.core.page_zoom(a2).unwrap(), 125);
    assert_eq!(view_zoom(&b, a1), 125);
    assert_eq!(view_zoom(&b, a2), 125);
    assert_eq!(view_zoom(&b, other), 100);
    assert_eq!(b.core.zoom_out(a2).unwrap(), 110);
    assert_eq!(b.core.reset_zoom(a1).unwrap(), 100);
    assert_eq!(view_zoom(&b, a2), 100);
    assert!(b.core.zoomed_sites().is_empty());
}

#[test]
fn a_tab_that_moves_to_a_zoomed_site_gets_its_zoom_and_loses_it_on_leaving() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    b.core.zoom_in(a).unwrap();
    let t = open(&mut b, "https://b.example/", false);
    assert_eq!(view_zoom(&b, t), 100);
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://a.example/next".into(),
    });
    assert_eq!(view_zoom(&b, t), 110);
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://b.example/back".into(),
    });
    assert_eq!(view_zoom(&b, t), 100);
}

#[test]
fn new_and_woken_views_get_their_site_zoom() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    b.core.zoom_out(a).unwrap();
    let again = open(&mut b, "https://a.example/other", false);
    assert_eq!(view_zoom(&b, again), 90);
    // A discarded tab's view is gone; when it wakes, the new view starts
    // at 100% in the engine and must be zoomed again.
    b.core.dispatch(Command::DiscardTab(a)).unwrap();
    assert!(b.engine.tab(a).is_none());
    b.core.dispatch(Command::ActivateTab(a)).unwrap();
    assert_eq!(view_zoom(&b, a), 90);
}

#[test]
fn private_zoom_is_separate_and_ends_with_the_private_session() {
    let mut b = browser();
    let normal = open(&mut b, "https://a.example/", false);
    let private = open(&mut b, "https://a.example/", true);
    b.core.zoom_in(private).unwrap();
    assert_eq!(view_zoom(&b, private), 110);
    assert_eq!(view_zoom(&b, normal), 100);
    assert!(
        b.core.zoomed_sites().is_empty(),
        "private zoom is not saved"
    );
    assert!(!String::from_utf8_lossy(&b.core.export_settings()).contains("a.example"));
    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let private = open(&mut b, "https://a.example/", true);
    assert_eq!(b.core.page_zoom(private).unwrap(), 100);
    assert_eq!(view_zoom(&b, private), 100);
}

#[test]
fn zoom_is_saved_with_the_settings_and_imported_into_open_tabs() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    b.core.zoom_in(a).unwrap();
    let bytes = b.core.export_settings();
    let decoded = Settings::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.site_zoom.get("a.example"), 110);

    let mut fresh = browser();
    let t = open(&mut fresh, "https://a.example/page", false);
    fresh.core.import_settings(&bytes).unwrap();
    assert_eq!(view_zoom(&fresh, t), 110);
    assert_eq!(fresh.core.zoomed_sites(), [("a.example".to_owned(), 110)]);
}

#[test]
fn bad_zoom_in_a_settings_file_is_rejected() {
    for bad in [
        r#"{"version":1,"site_zoom":{"a.example":123}}"#,
        r#"{"version":1,"site_zoom":{"a.example":"125"}}"#,
        r#"{"version":1,"site_zoom":{"a.example":70000}}"#,
        r#"{"version":1,"site_zoom":[]}"#,
        r#"{"version":1,"site_zoom":{"":125}}"#,
    ] {
        assert!(Settings::from_bytes(bad.as_bytes()).is_err(), "{bad}");
    }
    // Files from before zoom existed import with none.
    let old = Settings::from_bytes(br#"{"version":1}"#).unwrap();
    assert!(old.site_zoom.is_empty());
}

#[test]
fn burn_and_forget_this_site_forget_zoom() {
    let mut b = browser();
    let a = open(&mut b, "https://www.a.example/", false);
    let c = open(&mut b, "https://c.example/", false);
    b.core.zoom_in(a).unwrap();
    b.core.zoom_in(c).unwrap();
    let plan = b.core.forget_site("https://a.example/page").unwrap();
    assert!(plan.save_settings, "the settings file names the site");
    assert_eq!(view_zoom(&b, a), 100, "open tabs on the site reset");
    assert_eq!(view_zoom(&b, c), 110);
    assert_eq!(b.core.zoomed_sites(), [("c.example".to_owned(), 110)]);
    b.core.burn().unwrap();
    assert!(b.core.zoomed_sites().is_empty());
}

#[test]
fn forgetting_a_sites_zoom_resets_its_open_tabs() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    b.core.zoom_in(a).unwrap();
    b.core.forget_site_zoom("a.example");
    assert_eq!(view_zoom(&b, a), 100);
    assert!(b.core.zoomed_sites().is_empty());
}

#[test]
fn pages_without_a_site_cannot_be_zoomed() {
    let mut b = browser();
    let blank = b
        .core
        .dispatch(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    assert!(matches!(b.core.zoom_in(blank), Err(Error::NotAWebPage)));
    assert_eq!(b.core.page_zoom(blank).unwrap(), 100);
    assert!(b.core.zoom_in(TabId(999)).is_err());
}

#[test]
fn zoom_stops_at_the_ends() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    for _ in 0..20 {
        b.core.zoom_in(a).unwrap();
    }
    assert_eq!(b.core.page_zoom(a).unwrap(), 300);
    for _ in 0..20 {
        b.core.zoom_out(a).unwrap();
    }
    assert_eq!(b.core.page_zoom(a).unwrap(), 50);
}

#[test]
fn an_engine_that_cannot_zoom_reports_it_and_keeps_nothing() {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::without_page_zoom(caps(kind)));
    let a = open(&mut b, "https://a.example/", false);
    assert!(matches!(
        b.core.zoom_in(a),
        Err(Error::Port(pb_api::PortError::Unsupported))
    ));
    assert_eq!(b.core.page_zoom(a).unwrap(), 100);
    assert!(b.core.zoomed_sites().is_empty());
}

#[test]
fn regression_navigating_from_the_address_bar_applies_and_removes_zoom() {
    let mut b = browser();
    let a = open(&mut b, "https://a.example/", false);
    b.core.zoom_in(a).unwrap();
    let t = open(&mut b, "https://b.example/", false);
    // Navigate sets the URL at once; the engine then reports the same URL.
    for (url, want) in [("https://a.example/x", 110), ("https://c.example/", 100)] {
        b.core
            .dispatch(Command::Navigate {
                tab: t,
                url: url.into(),
            })
            .unwrap();
        b.core.handle_engine_event(EngineEvent::UrlChanged {
            tab: t,
            url: url.into(),
        });
        assert_eq!(view_zoom(&b, t), want, "{url}");
        assert_eq!(b.core.page_zoom(t).unwrap(), want);
    }
}
