//! The live-tab budget, recent-first order and tab search through the
//! bindings (ADR 0021).

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{BrowserCommand, BrowserCore, EngineEventInfo, default_policy};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

fn new_core() -> (Arc<FakeEngine>, Arc<BrowserCore>) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine.clone())),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    (engine, core)
}

/// Open a tab and report its page loaded, as the adapter would.
fn open(core: &BrowserCore, url: &str, private: bool) -> u64 {
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap()
        .active
        .unwrap();
    core.handle_engine_event(EngineEventInfo::LoadFinished { tab });
    tab
}

#[test]
fn a_shell_can_size_the_live_tab_budget_and_list_recent_tabs() {
    let (engine, core) = new_core();
    assert!(core.live_tab_limit() > 0);
    let a = open(&core, "https://a.example/", false);
    let b = open(&core, "https://b.example/", false);
    let c = open(&core, "https://c.example/", false);
    assert_eq!(core.set_live_tab_limit(2), 1);
    assert_eq!(engine.open_tabs().len(), 2);
    assert_eq!(core.recent_tabs(None, 10), [c, b, a]);
    let snap = core
        .dispatch(BrowserCommand::ActivateTab { tab: a })
        .unwrap();
    assert!(snap.tabs.iter().all(|t| t.id != b || t.discarded));
}

#[test]
fn a_shell_can_search_tabs_without_mixing_private_and_normal() {
    let (_, core) = new_core();
    let n = open(&core, "https://news.example/", false);
    let p = open(&core, "https://news.example/p", true);
    assert_eq!(core.find_tabs("NEWS".into(), None, 10), [n, p]);
    assert_eq!(core.find_tabs("news".into(), Some(true), 10), [p]);
    assert!(core.find_tabs(String::new(), None, 10).is_empty());
}

#[test]
fn recent_tabs_can_be_filtered_by_window_mode() {
    let (_, core) = new_core();
    let n = open(&core, "https://a.example/", false);
    let p = open(&core, "https://b.example/", true);
    assert_eq!(core.recent_tabs(Some(false), 10), [n]);
    assert_eq!(core.recent_tabs(Some(true), 10), [p]);
}

#[test]
fn a_shell_gets_merged_address_bar_rows_and_a_completion() {
    let (_, core) = new_core();
    let open_tab = open(&core, "https://github.com/nm", false);
    let current = open(&core, "https://news.example/", false);
    let info = core.address_bar_rows(
        "git".into(),
        false,
        Some(current),
        vec![pb_ffi::SuggestionInfo {
            url: "https://gitlab.com/".into(),
            title: None,
            bookmarked: true,
        }],
        8,
    );
    assert!(
        matches!(&info.rows[0], pb_ffi::AddressRowInfo::Go { url } if url == "https://github.com/")
    );
    assert!(
        matches!(&info.rows[1], pb_ffi::AddressRowInfo::SwitchToTab { tab, .. } if *tab == open_tab)
    );
    assert!(matches!(
        info.rows[2],
        pb_ffi::AddressRowInfo::Page {
            bookmarked: true,
            ..
        }
    ));
    assert_eq!(info.completion.as_deref(), Some("github.com/"));
    assert_eq!(format!("{info:?}"), "AddressBarInfo");
}
