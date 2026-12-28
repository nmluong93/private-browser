use super::*;

fn open(state: &mut BrowserState, url: Option<&str>) -> TabId {
    open_with(state, url, false)
}

fn open_with(state: &mut BrowserState, url: Option<&str>, private: bool) -> TabId {
    state
        .apply(Command::OpenTab {
            url: url.map(str::to_owned),
            private,
        })
        .unwrap();
    state.active().unwrap()
}

fn ids(state: &BrowserState) -> Vec<TabId> {
    state.tabs().iter().map(|t| t.id).collect()
}

fn restored(url: &str) -> RestoredTab {
    RestoredTab {
        url: url.into(),
        title: Some("T".into()),
        pinned: false,
    }
}

#[test]
fn opening_a_tab_focuses_it_and_asks_engine_to_open_and_load() {
    let mut s = BrowserState::default();
    let effects = s
        .apply(Command::OpenTab {
            url: Some("https://a.test/".into()),
            private: true,
        })
        .unwrap();
    let id = s.active().unwrap();
    assert_eq!(
        effects,
        vec![
            Effect::OpenTab { id, private: true },
            Effect::LoadUrl(id, "https://a.test/".into()),
        ]
    );
    assert!(s.tabs()[0].private);
    assert!(s.tabs()[0].loading);
}

#[test]
fn opening_a_blank_tab_does_not_load_anything() {
    let mut s = BrowserState::default();
    let effects = s
        .apply(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap();
    assert_eq!(effects.len(), 1);
}

#[test]
fn tab_ids_are_never_reused() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    s.apply(Command::CloseTab(a)).unwrap();
    let b = open(&mut s, None);
    assert_ne!(a, b);
}

#[test]
fn closing_active_tab_focuses_the_next_one() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    let b = open(&mut s, None);
    let _c = open(&mut s, None);
    s.apply(Command::ActivateTab(a)).unwrap();
    s.apply(Command::CloseTab(a)).unwrap();
    assert_eq!(s.active(), Some(b));
}

#[test]
fn closing_last_positioned_active_tab_focuses_the_previous_one() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    let b = open(&mut s, None);
    s.apply(Command::CloseTab(b)).unwrap();
    assert_eq!(s.active(), Some(a));
}

#[test]
fn closing_an_inactive_tab_keeps_focus() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    let b = open(&mut s, None);
    s.apply(Command::CloseTab(a)).unwrap();
    assert_eq!(s.active(), Some(b));
}

#[test]
fn closing_the_only_tab_leaves_no_active_tab() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    s.apply(Command::CloseTab(a)).unwrap();
    assert!(s.tabs().is_empty());
    assert_eq!(s.active(), None);
}

#[test]
fn navigate_updates_url_and_emits_load() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    let effects = s
        .apply(Command::Navigate {
            tab: a,
            url: "https://b.test/".into(),
        })
        .unwrap();
    assert_eq!(effects, vec![Effect::LoadUrl(a, "https://b.test/".into())]);
    let tab = s.tab(a).unwrap();
    assert_eq!(tab.url.as_deref(), Some("https://b.test/"));
    assert!(tab.loading);
}

#[test]
fn commands_on_unknown_tab_fail_and_leave_state_unchanged() {
    let mut s = BrowserState::default();
    open(&mut s, None);
    let before = s.clone();
    let ghost = TabId(999);
    for cmd in [
        Command::CloseTab(ghost),
        Command::ActivateTab(ghost),
        Command::Navigate {
            tab: ghost,
            url: "https://x.test/".into(),
        },
        Command::GoBack(ghost),
        Command::GoForward(ghost),
        Command::Reload(ghost),
        Command::Stop(ghost),
        Command::DiscardTab(ghost),
    ] {
        assert_eq!(s.apply(cmd), Err(Error::UnknownTab(999)));
    }
    assert_eq!(s, before);
}

#[test]
fn back_and_forward_need_history() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    assert_eq!(s.apply(Command::GoBack(a)), Err(Error::CannotGoBack(a.0)));
    assert_eq!(
        s.apply(Command::GoForward(a)),
        Err(Error::CannotGoForward(a.0))
    );
    let tab = s.tab_mut(0);
    tab.can_go_back = true;
    tab.can_go_forward = true;
    assert_eq!(s.apply(Command::GoBack(a)), Ok(vec![Effect::GoBack(a)]));
    assert_eq!(
        s.apply(Command::GoForward(a)),
        Ok(vec![Effect::GoForward(a)])
    );
}

#[test]
fn reload_and_stop_drive_the_loading_flag() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    assert_eq!(s.apply(Command::Reload(a)), Ok(vec![Effect::Reload(a)]));
    assert!(s.tab(a).unwrap().loading);
    assert_eq!(s.apply(Command::Stop(a)), Ok(vec![Effect::Stop(a)]));
    assert!(!s.tab(a).unwrap().loading);
}

#[test]
fn a_closed_tab_reopens_at_its_old_position_with_its_page() {
    let mut s = BrowserState::default();
    let _a = open(&mut s, Some("https://a.test/"));
    let b = open(&mut s, Some("https://b.test/"));
    let _c = open(&mut s, Some("https://c.test/"));
    s.apply(Command::CloseTab(b)).unwrap();
    assert!(s.can_reopen_closed_tab());

    let effects = s.apply(Command::ReopenClosedTab).unwrap();
    let reopened = s.active().unwrap();
    assert_eq!(s.tabs()[1].id, reopened);
    assert_eq!(
        effects,
        vec![
            Effect::OpenTab {
                id: reopened,
                private: false
            },
            Effect::LoadUrl(reopened, "https://b.test/".into()),
        ]
    );
    assert!(!s.can_reopen_closed_tab());
    assert_eq!(
        s.apply(Command::ReopenClosedTab),
        Err(Error::NothingToReopen)
    );
}

#[test]
fn private_tabs_are_never_remembered_after_closing() {
    let mut s = BrowserState::default();
    let p = open_with(&mut s, Some("https://secret.test/"), true);
    s.apply(Command::CloseTab(p)).unwrap();
    assert!(!s.can_reopen_closed_tab());
    assert_eq!(
        s.apply(Command::ReopenClosedTab),
        Err(Error::NothingToReopen)
    );
}

#[test]
fn closing_a_blank_tab_leaves_nothing_to_reopen() {
    let mut s = BrowserState::default();
    let blank = open(&mut s, None);
    s.apply(Command::CloseTab(blank)).unwrap();
    assert!(!s.can_reopen_closed_tab());
}

#[test]
fn closed_tab_memory_is_bounded() {
    let mut s = BrowserState::default();
    for n in 0..MAX_CLOSED_TABS + 10 {
        let t = open(&mut s, Some(&format!("https://{n}.test/")));
        s.apply(Command::CloseTab(t)).unwrap();
    }
    assert_eq!(s.closed.len(), MAX_CLOSED_TABS);
    s.apply(Command::ReopenClosedTab).unwrap();
    let last = format!("https://{}.test/", MAX_CLOSED_TABS + 9);
    assert_eq!(s.active_tab().unwrap().url.as_deref(), Some(last.as_str()));
}

#[test]
fn closing_all_private_tabs_keeps_normal_ones_and_refocuses() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let p1 = open_with(&mut s, Some("https://p1.test/"), true);
    let b = open(&mut s, Some("https://b.test/"));
    let p2 = open_with(&mut s, None, true);
    let effects = s.apply(Command::CloseAllPrivateTabs).unwrap();
    assert_eq!(effects, vec![Effect::CloseTab(p1), Effect::CloseTab(p2)]);
    assert_eq!(ids(&s), vec![a, b]);
    assert_eq!(s.active(), Some(b));
    assert!(!s.can_reopen_closed_tab());
}

#[test]
fn closing_all_private_tabs_with_none_open_changes_nothing() {
    let mut s = BrowserState::default();
    open(&mut s, None);
    let before = s.clone();
    assert_eq!(s.apply(Command::CloseAllPrivateTabs), Ok(Vec::new()));
    assert_eq!(s, before);
}

#[test]
fn a_discarded_tab_closes_its_view_and_reloads_when_activated() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let b = open(&mut s, None);
    assert_eq!(
        s.apply(Command::DiscardTab(a)),
        Ok(vec![Effect::CloseTab(a)])
    );
    assert!(s.tab(a).unwrap().discarded);
    // Discarding twice is a no-op.
    assert_eq!(s.apply(Command::DiscardTab(a)), Ok(Vec::new()));

    let effects = s.apply(Command::ActivateTab(a)).unwrap();
    assert_eq!(
        effects,
        vec![
            Effect::OpenTab {
                id: a,
                private: false
            },
            Effect::LoadUrl(a, "https://a.test/".into()),
        ]
    );
    assert!(!s.tab(a).unwrap().discarded);
    assert_eq!(
        s.apply(Command::DiscardTab(a)),
        Err(Error::CannotDiscardActiveTab(a.0))
    );
    let _ = b;
}

#[test]
fn closing_a_discarded_tab_needs_no_engine_call() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    open(&mut s, None);
    s.apply(Command::DiscardTab(a)).unwrap();
    assert_eq!(s.apply(Command::CloseTab(a)), Ok(Vec::new()));
}

#[test]
fn closing_the_active_tab_wakes_a_discarded_neighbour() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let b = open(&mut s, None);
    s.apply(Command::DiscardTab(a)).unwrap();
    let effects = s.apply(Command::CloseTab(b)).unwrap();
    assert_eq!(effects[0], Effect::CloseTab(b));
    assert_eq!(
        effects[1],
        Effect::OpenTab {
            id: a,
            private: false
        }
    );
    assert_eq!(s.active(), Some(a));
}

#[test]
fn restored_tabs_are_placeholders_and_only_the_focused_one_loads() {
    let mut s = BrowserState::default();
    let effects = s
        .apply(Command::RestoreTabs {
            tabs: vec![
                restored("https://a.test/"),
                restored("https://b.test/"),
                restored("https://c.test/"),
            ],
            active: Some(1),
        })
        .unwrap();
    let focused = s.active().unwrap();
    assert_eq!(focused, s.tabs()[1].id);
    assert_eq!(
        effects,
        vec![
            Effect::OpenTab {
                id: focused,
                private: false
            },
            Effect::LoadUrl(focused, "https://b.test/".into()),
        ]
    );
    let discarded: Vec<bool> = s.tabs().iter().map(|t| t.discarded).collect();
    assert_eq!(discarded, vec![true, false, true]);
    assert_eq!(s.tabs()[0].title.as_deref(), Some("T"));
}

#[test]
fn restoring_without_focus_keeps_the_current_tab() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    let effects = s
        .apply(Command::RestoreTabs {
            tabs: vec![restored("https://a.test/")],
            active: None,
        })
        .unwrap();
    assert!(effects.is_empty());
    assert_eq!(s.active(), Some(a));
}

#[test]
fn tab_count_is_bounded() {
    let mut s = BrowserState::default();
    let many = vec![restored("https://a.test/"); MAX_TABS];
    s.apply(Command::RestoreTabs {
        tabs: many,
        active: None,
    })
    .unwrap();
    let before = s.clone();
    assert_eq!(
        s.apply(Command::OpenTab {
            url: None,
            private: false
        }),
        Err(Error::TooManyTabs { limit: MAX_TABS })
    );
    assert_eq!(
        s.apply(Command::RestoreTabs {
            tabs: vec![restored("https://b.test/")],
            active: None
        }),
        Err(Error::TooManyTabs { limit: MAX_TABS })
    );
    assert_eq!(s, before);
}

#[test]
fn snapshots_share_unchanged_tabs() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let b = open(&mut s, Some("https://b.test/"));
    let snapshot = s.clone();
    s.apply(Command::Navigate {
        tab: b,
        url: "https://c.test/".into(),
    })
    .unwrap();
    // The untouched tab is the same allocation in both; the changed one is not.
    assert!(Arc::ptr_eq(&snapshot.tabs()[0], &s.tabs()[0]));
    assert!(!Arc::ptr_eq(&snapshot.tabs()[1], &s.tabs()[1]));
    assert_eq!(
        snapshot.tab(b).unwrap().url.as_deref(),
        Some("https://b.test/")
    );
    let _ = a;
}

#[test]
fn memory_pressure_discards_background_tabs_but_not_private_or_active_ones() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let p = open_with(&mut s, Some("https://p.test/"), true);
    let b = open(&mut s, Some("https://b.test/"));
    let c = open(&mut s, Some("https://c.test/"));
    s.apply(Command::DiscardTab(b)).unwrap();
    let effects = s.apply(Command::DiscardBackgroundTabs).unwrap();
    assert_eq!(effects, vec![Effect::CloseTab(a)]);
    let discarded: Vec<bool> = s.tabs().iter().map(|t| t.discarded).collect();
    assert_eq!(discarded, vec![true, false, true, false]);
    assert_eq!(s.active(), Some(c));
    let _ = p;
}

#[test]
fn restoring_without_focus_into_an_empty_browser_shows_the_last_tab() {
    let mut s = BrowserState::default();
    s.apply(Command::RestoreTabs {
        tabs: vec![restored("https://a.test/"), restored("https://b.test/")],
        active: None,
    })
    .unwrap();
    assert_eq!(s.active(), Some(s.tabs()[1].id));
    assert!(!s.tabs()[1].discarded);
}

#[test]
fn burn_clears_website_data_before_and_after_closing_every_live_tab() {
    let mut s = BrowserState::default();
    let a = open(&mut s, Some("https://a.test/"));
    let b = open_with(&mut s, Some("https://b.test/"), true);
    let c = open(&mut s, Some("https://c.test/"));
    s.apply(Command::DiscardTab(a)).unwrap();
    s.apply(Command::CloseTab(c)).unwrap();
    assert!(s.can_reopen_closed_tab());

    let effects = s.apply(Command::Burn).unwrap();
    assert_eq!(
        effects,
        vec![
            Effect::ClearWebsiteData,
            Effect::CloseTab(b),
            Effect::ClearWebsiteData
        ]
    );
    assert!(s.tabs().is_empty());
    assert_eq!(s.active(), None);
    assert!(!s.can_reopen_closed_tab(), "burned tabs cannot come back");
    assert_eq!(
        s.apply(Command::ReopenClosedTab).err(),
        Some(Error::NothingToReopen)
    );
}

#[test]
fn burning_an_empty_browser_still_clears_website_data() {
    let mut s = BrowserState::default();
    assert_eq!(
        s.apply(Command::Burn).unwrap(),
        vec![Effect::ClearWebsiteData, Effect::ClearWebsiteData]
    );
}

#[test]
fn tab_ids_are_not_reused_after_a_burn() {
    let mut s = BrowserState::default();
    let a = open(&mut s, None);
    s.apply(Command::Burn).unwrap();
    assert_ne!(open(&mut s, None), a);
}
