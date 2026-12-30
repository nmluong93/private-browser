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
fn a_shell_can_load_what_a_page_asked_for_without_showing_its_address() {
    let (_, core) = new_core();
    let page = "https://a.example/";
    let tab = open(&core, page, false);
    core.handle_engine_event(EngineEventInfo::UrlChanged {
        tab,
        url: page.into(),
    });
    let url = "https://b.example/".to_owned();
    let snap = core
        .dispatch(BrowserCommand::NavigateFromPage {
            tab,
            url: url.clone(),
        })
        .unwrap();
    assert_eq!(snap.tabs[0].url.as_deref(), Some(page));
    core.handle_engine_event(EngineEventInfo::LoadingUrl { tab, url });
    assert_eq!(core.snapshot().tabs[0].url.as_deref(), Some(page));
    let shown = pb_ffi::display_host("https://www.a.example:81/b.example".into());
    assert_eq!(shown.as_deref(), Some("a.example:81"));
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

#[test]
fn a_shell_can_close_selected_tabs_and_inactive_tabs() {
    let (_, core) = new_core();
    core.set_stats_day(100);
    let a = open(&core, "https://a.example/", false);
    let b = open(&core, "https://b.example/", false);
    let c = open(&core, "https://c.example/", false);
    let snap = core
        .dispatch(BrowserCommand::CloseTabs { tabs: vec![a, b] })
        .unwrap();
    assert_eq!(snap.tabs.len(), 1);
    open(&core, "https://d.example/", false);
    open(&core, "https://e.example/", false);
    let mut policy = default_policy();
    assert_eq!(policy.close_inactive_tabs, pb_ffi::TabRetentionKind::Never);
    policy.close_inactive_tabs = pb_ffi::TabRetentionKind::OneDay;
    core.set_policy(policy).unwrap();
    core.set_stats_day(100);
    core.dispatch(BrowserCommand::ActivateTab { tab: c })
        .unwrap();
    core.set_stats_day(102);
    assert_eq!(core.close_inactive_tabs().unwrap(), 2);
    assert_eq!(core.snapshot().tabs.len(), 1);
}

#[test]
fn a_shell_can_find_in_page_and_show_the_matches() {
    use pb_api::FindRequest;
    use pb_ports::fakes::EngineCall;
    let (engine, core) = new_core();
    let tab = open(&core, "https://a.example/", false);
    core.dispatch(BrowserCommand::FindInPage {
        tab,
        query: "privacy".into(),
    })
    .unwrap();
    core.handle_engine_event(EngineEventInfo::FindResult {
        tab,
        current: 2,
        total: 4,
    });
    let find = core.snapshot().tabs[0].find.clone().unwrap();
    assert_eq!(
        (find.query.as_str(), find.current, find.total),
        ("privacy", 2, 4)
    );
    assert!(!format!("{find:?}").contains("privacy"));
    core.dispatch(BrowserCommand::FindNext { tab }).unwrap();
    core.dispatch(BrowserCommand::FindPrevious { tab }).unwrap();
    let snap = core.dispatch(BrowserCommand::StopFinding { tab }).unwrap();
    assert!(snap.tabs[0].find.is_none());
    let steps: Vec<_> = engine
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            EngineCall::Find(_, r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(
        steps,
        [
            FindRequest::Start("privacy".into()),
            FindRequest::Next,
            FindRequest::Previous,
            FindRequest::Stop,
        ]
    );
    assert_eq!(pb_ffi::max_find_query_chars(), 256);
}

#[test]
fn a_shell_can_list_and_reopen_recently_closed_tabs() {
    let (_, core) = new_core();
    let a = open(&core, "https://a.example/", false);
    let b = open(&core, "https://b.example/", false);
    open(&core, "https://c.example/", false);
    core.dispatch(BrowserCommand::CloseTab { tab: a }).unwrap();
    core.dispatch(BrowserCommand::CloseTab { tab: b }).unwrap();
    let list = core.recently_closed(10);
    let urls: Vec<&str> = list.iter().map(|c| c.url.as_str()).collect();
    assert_eq!(urls, ["https://b.example/", "https://a.example/"]);
    assert!(!format!("{list:?}").contains("example"));
    assert_eq!(core.recently_closed(1).len(), 1);
    core.dispatch(BrowserCommand::ReopenClosedTabAt { position: 1 })
        .unwrap();
    assert_eq!(core.recently_closed(10).len(), 1);
    core.dispatch(BrowserCommand::ClearClosedTabs).unwrap();
    assert!(core.recently_closed(10).is_empty());
    assert!(core.dispatch(BrowserCommand::ReopenClosedTab).is_err());
}

#[test]
fn a_shell_can_show_sound_and_mute_a_tab() {
    let (engine, core) = new_core();
    let tab = open(&core, "https://a.example/", false);
    core.handle_engine_event(EngineEventInfo::AudioChanged { tab, playing: true });
    assert!(core.snapshot().tabs[0].playing_audio);
    let snap = core
        .dispatch(BrowserCommand::SetTabMuted { tab, muted: true })
        .unwrap();
    assert!(snap.tabs[0].muted);
    assert!(engine.tab(pb_api::TabId(tab)).unwrap().muted);
}

#[test]
fn a_shell_can_request_the_desktop_site() {
    let (engine, core) = new_core();
    let tab = open(&core, "https://a.example/", false);
    let snap = core
        .dispatch(BrowserCommand::SetDesktopMode { tab, desktop: true })
        .unwrap();
    assert!(snap.tabs[0].desktop_mode);
    assert!(snap.tabs[0].loading, "the page reloads");
    assert!(engine.tab(pb_api::TabId(tab)).unwrap().desktop);
}

#[test]
fn a_shell_can_close_duplicate_tabs() {
    let (_, core) = new_core();
    open(&core, "https://a.example/", false);
    open(&core, "https://b.example/", false);
    open(&core, "https://a.example/", false);
    let dups = core.duplicate_tabs(false);
    assert_eq!(dups.len(), 1);
    let snap = core
        .dispatch(BrowserCommand::CloseTabs { tabs: dups })
        .unwrap();
    assert_eq!(snap.tabs.len(), 2);
    assert!(core.duplicate_tabs(false).is_empty());
}

#[test]
fn the_theme_choice_is_saved_with_the_settings() {
    use pb_ffi::ThemeKind;
    let (_, core) = new_core();
    assert_eq!(core.theme(), ThemeKind::System);
    for theme in [ThemeKind::Light, ThemeKind::Dark] {
        core.set_theme(theme);
        let (_, other) = new_core();
        other.import_settings(core.export_settings()).unwrap();
        assert_eq!(other.theme(), theme);
    }
}

#[test]
fn a_shell_can_ask_for_rows_without_a_completion() {
    let (_, core) = new_core();
    open(&core, "https://github.com/", false);
    let info = core.address_bar_rows_as_typed("git".into(), false, None, vec![], 8);
    assert_eq!(info.completion, None);
    assert!(matches!(
        info.rows[0],
        pb_ffi::AddressRowInfo::Search { .. }
    ));
}

#[test]
fn a_shell_can_show_recent_pages_before_typing() {
    let (_, core) = new_core();
    let history = vec![pb_ffi::SuggestionInfo {
        url: "https://a.example/".into(),
        title: None,
        bookmarked: false,
    }];
    let rows = core.address_bar_recent(false, None, history.clone(), 6);
    assert_eq!(rows.len(), 1);
    assert!(core.address_bar_recent(true, None, history, 6).is_empty());
}
