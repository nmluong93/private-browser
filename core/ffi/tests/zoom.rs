//! Page zoom per site through the bindings (ADR 0026).

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{BrowserCommand, BrowserCore, BrowserError, default_policy, zoom_levels};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

#[test]
fn a_shell_can_zoom_a_site_list_it_and_forget_it() {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some("https://a.example/".into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    assert_eq!(core.zoom_in(tab).unwrap(), 110);
    assert_eq!(core.zoom_in(tab).unwrap(), 125);
    assert_eq!(core.zoom_out(tab).unwrap(), 110);
    assert_eq!(core.page_zoom(tab).unwrap(), 110);
    assert_eq!(
        engine.tab(pb_api::TabId(tab)).unwrap().zoom,
        Some(110),
        "the adapter was asked to zoom"
    );
    let sites = core.zoomed_sites();
    assert_eq!(sites.len(), 1);
    assert_eq!(
        (sites[0].site.as_str(), sites[0].percent),
        ("a.example", 110)
    );
    assert!(!format!("{sites:?}").contains("a.example"));
    core.forget_site_zoom("a.example".into());
    assert_eq!(core.page_zoom(tab).unwrap(), 100);
    assert_eq!(core.reset_zoom(tab).unwrap(), 100);
    assert!(matches!(
        core.zoom_in(999),
        Err(BrowserError::UnknownTab { .. })
    ));
    let levels = zoom_levels();
    assert!(levels.contains(&100) && levels.windows(2).all(|w| w[0] < w[1]));
}
