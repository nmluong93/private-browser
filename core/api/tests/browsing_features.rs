//! End-to-end tests of navigation, the address bar, engine events, site
//! shields, settings and sessions, against fake ports.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    AddressInput, Command, Decision, EngineEvent, EnginePrivacy, Error, PrivacyPolicy,
    SearchEngine, TabId,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{Browser, EngineKind, Kind, WEB, caps};

const KINDS: [EngineKind; 3] = support::ALL_KINDS;

fn browser() -> Browser {
    Browser::with_filters(EngineKind::WebKit)
}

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
fn the_engine_gets_the_privacy_settings_at_start_and_on_change() {
    let b = browser();
    assert_eq!(
        b.engine.privacy(),
        Some(EnginePrivacy {
            block_third_party_cookies: true,
            send_gpc: true,
            https_only: true,
        })
    );
    let mut b = b;
    b.core
        .set_policy(PrivacyPolicy {
            send_gpc: false,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    assert!(!b.engine.privacy().unwrap().send_gpc);
    assert!(!b.core.policy().send_gpc);
}

#[test]
fn typing_an_address_loads_it_and_typing_words_searches() {
    let mut b = browser();
    let snap = b
        .core
        .submit_address_bar("shop.example/cart?fbclid=abc", None, false)
        .unwrap();
    let tab = snap.active().unwrap();
    assert_eq!(
        snap.tab(tab).unwrap().url.as_deref(),
        Some("https://shop.example/cart")
    );

    let snap = b
        .core
        .submit_address_bar("private browser", Some(tab), false)
        .unwrap();
    assert_eq!(
        snap.tab(tab).unwrap().url.as_deref(),
        Some("https://duckduckgo.com/?q=private+browser")
    );
    assert_eq!(snap.tabs().len(), 1);
}

#[test]
fn the_search_engine_follows_the_policy() {
    let mut b = browser();
    b.core
        .set_policy(PrivacyPolicy {
            search_engine: SearchEngine::BraveSearch,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    assert_eq!(
        b.core.classify_address_bar("cats").unwrap(),
        AddressInput::Search("https://search.brave.com/search?q=cats".into())
    );
}

#[test]
fn a_chosen_google_is_used_and_survives_a_restart() {
    let mut b = browser();
    b.core
        .set_policy(PrivacyPolicy {
            search_engine: SearchEngine::Google,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let saved = b.core.export_settings();

    let mut fresh = browser();
    fresh.core.import_settings(&saved).unwrap();
    assert_eq!(
        fresh.core.classify_address_bar("cats").unwrap(),
        AddressInput::Search("https://www.google.com/search?q=cats".into())
    );
}

#[test]
fn typing_a_script_url_is_refused_and_changes_nothing() {
    let mut b = browser();
    let before = b.core.snapshot();
    assert_eq!(
        b.core
            .submit_address_bar("javascript:alert(document.cookie)", None, false)
            .err(),
        Some(Error::Privacy(pb_api::PrivacyError::DisallowedScheme))
    );
    assert_eq!(b.core.snapshot(), before);
    assert!(b.engine.calls().is_empty());
}

#[test]
fn back_and_forward_follow_the_engine_history() {
    let mut b = browser();
    let tab = open(&mut b, WEB[0].url);
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: WEB[1].url.into(),
        })
        .unwrap();
    b.echo_engine_events();
    let snap = b.core.snapshot();
    assert!(snap.tab(tab).unwrap().can_go_back);
    assert!(!snap.tab(tab).unwrap().can_go_forward);

    b.core.dispatch(Command::GoBack(tab)).unwrap();
    b.echo_engine_events();
    let t = b.core.snapshot().tab(tab).unwrap().clone();
    assert_eq!(
        t.url.as_deref(),
        Some("https://news.example/world/story?id=7")
    );
    assert!(t.can_go_forward);

    b.core.dispatch(Command::GoForward(tab)).unwrap();
    b.core.dispatch(Command::Reload(tab)).unwrap();
    b.core.dispatch(Command::Stop(tab)).unwrap();
    let calls = b.engine.calls();
    assert_eq!(
        calls[calls.len() - 3..],
        [
            EngineCall::Forward(tab),
            EngineCall::Reload(tab),
            EngineCall::Stop(tab)
        ]
    );
}

#[test]
fn page_events_update_the_tab_and_hostile_urls_are_not_shown() {
    let mut b = browser();
    let tab = open(&mut b, WEB[0].url);
    assert!(b.core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: "\u{202E}Login\n".into(),
    }));
    assert!(b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab,
        url: "data:text/html,<h1>Your bank</h1>".into(),
    }));
    let t = b.core.snapshot().tab(tab).unwrap().clone();
    assert_eq!(t.title.as_deref(), Some("Login"));
    assert_eq!(t.url, None);
    // Events for a closed tab are ignored.
    b.core.dispatch(Command::CloseTab(tab)).unwrap();
    assert!(!b.core.handle_engine_event(EngineEvent::LoadStarted(tab)));
}

#[test]
fn turning_shields_off_for_a_site_allows_its_requests_on_every_engine() {
    for kind in KINDS {
        let mut b = Browser::with_filters(kind);
        let page = &WEB[0];
        let tab = open(&mut b, page.url);
        let url = b.core.snapshot().tab(tab).unwrap().url.clone().unwrap();
        let ad = page.subs.iter().find(|s| s.kind == Kind::Unwanted).unwrap();
        assert_eq!(b.decide(&url, ad), Decision::Block, "{kind:?}");

        b.core.set_site_shields(tab, false).unwrap();
        assert_eq!(b.decide(&url, ad), Decision::Allow, "{kind:?}");
        assert!(!b.core.shields_status(tab).unwrap().enabled);
        assert_eq!(b.engine.calls().last(), Some(&EngineCall::Reload(tab)));

        // Other sites keep their shields.
        let other = &WEB[3];
        let other_ad = other
            .subs
            .iter()
            .find(|s| s.kind == Kind::Unwanted)
            .unwrap();
        assert_eq!(b.decide(other.url, other_ad), Decision::Block, "{kind:?}");

        b.core.set_site_shields(tab, true).unwrap();
        assert_eq!(b.decide(&url, ad), Decision::Block, "{kind:?}");
    }
}

#[test]
fn site_exceptions_survive_a_rule_update() {
    let mut b = browser();
    let page = &WEB[0];
    let tab = open(&mut b, page.url);
    let url = b.core.snapshot().tab(tab).unwrap().url.clone().unwrap();
    b.core.set_site_shields(tab, false).unwrap();
    let strategy = b.core.blocking_strategy();
    let lists = vec![pb_api::FilterList::new(support::FILTERS).unwrap()];
    b.core
        .install_rules(pb_api::compile(strategy, lists).unwrap())
        .unwrap();
    let ad = page.subs.iter().find(|s| s.kind == Kind::Unwanted).unwrap();
    assert_eq!(b.decide(&url, ad), Decision::Allow);
}

#[test]
fn the_shields_badge_counts_blocked_requests_per_page() {
    let mut b = browser();
    let tab = open(&mut b, WEB[0].url);
    b.echo_engine_events();
    let status = b.core.shields_status(tab).unwrap();
    let unwanted = WEB[0]
        .subs
        .iter()
        .filter(|s| s.kind == Kind::Unwanted)
        .count();
    assert!(status.enabled && status.can_toggle);
    assert_eq!(status.blocked as usize, unwanted);

    let blank = b
        .core
        .dispatch(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    assert!(!b.core.shields_status(blank).unwrap().can_toggle);
    assert_eq!(
        b.core.set_site_shields(blank, false),
        Err(Error::NotAWebPage)
    );
}

#[test]
fn settings_round_trip_to_a_new_browser() {
    let mut b = browser();
    let tab = open(&mut b, WEB[0].url);
    b.core.set_site_shields(tab, false).unwrap();
    b.core
        .set_policy(PrivacyPolicy {
            search_engine: SearchEngine::Startpage,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let saved = b.core.export_settings();

    let mut fresh = browser();
    let settings = fresh.core.import_settings(&saved).unwrap();
    assert_eq!(fresh.core.settings(), settings);
    assert_eq!(fresh.core.policy().search_engine, SearchEngine::Startpage);
    let ad = WEB[0]
        .subs
        .iter()
        .find(|s| s.kind == Kind::Unwanted)
        .unwrap();
    let url = b.core.snapshot().tab(tab).unwrap().url.clone().unwrap();
    assert_eq!(fresh.decide(&url, ad), Decision::Allow);
}

#[test]
fn bad_settings_change_nothing() {
    let mut b = browser();
    let before = b.core.settings();
    assert!(
        b.core
            .import_settings(b"{\"version\":1,\"privacy\":[]}")
            .is_err()
    );
    assert_eq!(b.core.settings(), before);
}

#[test]
fn private_tabs_are_never_saved_in_the_session() {
    let mut b = browser();
    open(&mut b, WEB[0].url);
    b.core
        .dispatch(Command::OpenTab {
            url: Some("https://secret.example/inbox".into()),
            private: true,
        })
        .unwrap();
    let saved = String::from_utf8(b.core.export_session()).unwrap();
    assert!(!saved.contains("secret"), "{saved}");
    assert!(saved.contains("news.example"));
}

#[test]
fn memory_pressure_discards_background_tabs_and_they_reload_when_shown() {
    let mut b = Browser::new(
        EngineKind::WebKit,
        FakeEngine::with_capabilities(caps(EngineKind::WebKit)),
    );
    let a = open(&mut b, WEB[0].url);
    let c = open(&mut b, WEB[1].url);
    assert_eq!(b.core.on_memory_pressure().unwrap(), 1);
    assert_eq!(b.engine.open_tabs(), vec![c]);

    b.core.dispatch(Command::ActivateTab(a)).unwrap();
    assert_eq!(b.engine.open_tabs(), vec![a, c]);
    let calls = b.engine.calls();
    assert_eq!(
        calls[calls.len() - 2..],
        [
            EngineCall::Open {
                id: a,
                private: false
            },
            EngineCall::Load(a, "https://news.example/world/story?id=7".into()),
        ]
    );
}

#[test]
fn a_closed_tab_can_be_reopened() {
    let mut b = browser();
    let a = open(&mut b, WEB[2].url);
    b.core.dispatch(Command::CloseTab(a)).unwrap();
    let snap = b.core.dispatch(Command::ReopenClosedTab).unwrap();
    let t = snap.active_tab().unwrap();
    assert_ne!(t.id, a);
    assert_eq!(t.url.as_deref(), Some("https://shop.example/cart"));
}

#[test]
fn regression_private_tabs_cannot_add_saved_site_exceptions() {
    let mut b = browser();
    let p = b
        .core
        .dispatch(Command::OpenTab {
            url: Some("https://secret.example/".into()),
            private: true,
        })
        .unwrap()
        .active()
        .unwrap();
    assert!(!b.core.shields_status(p).unwrap().can_toggle);
    assert_eq!(b.core.set_site_shields(p, false), Err(Error::PrivateTab));
    let saved = String::from_utf8(b.core.export_settings()).unwrap();
    assert!(!saved.contains("secret"), "{saved}");
}

#[test]
fn regression_closing_all_private_tabs_removes_them_even_if_the_engine_fails() {
    let kind = EngineKind::WebKit;
    let mut b = Browser::new(kind, FakeEngine::with_failing_closes(caps(kind)));
    let normal = open(&mut b, WEB[0].url);
    for _ in 0..2 {
        b.core
            .dispatch(Command::OpenTab {
                url: Some(WEB[1].url.into()),
                private: true,
            })
            .unwrap();
    }
    let snap = b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    assert!(snap.tabs().iter().all(|t| !t.private));
    assert_eq!(snap.active(), Some(normal));
}

#[test]
fn importing_settings_reports_when_they_weaken_privacy() {
    let lax = pb_api::Settings {
        policy: PrivacyPolicy {
            https_only: false,
            ..PrivacyPolicy::default()
        },
        site_exceptions: pb_api::SiteExceptions::new(),
        site_permissions: pb_api::SitePermissions::new(),
        site_zoom: pb_api::SiteZoom::new(),
        theme: pb_api::Theme::System,
    };
    let decoded = pb_api::Settings::from_bytes(&lax.to_bytes()).unwrap();
    assert!(decoded.policy.is_weaker_than(browser().core.policy()));
}
