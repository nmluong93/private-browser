//! Site permissions (camera, microphone, location, notifications):
//! prompts, remembered answers, private tabs, Burn and settings
//! (ADR 0015), against fake ports.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, EngineEvent, Error, LoadError, Permission, PermissionAnswer, PermissionChoice,
    PermissionPrompt, PrivacyPolicy, Settings, TabId,
};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::PerRequest;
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

fn navigate(b: &mut Browser, tab: TabId, url: &str) {
    b.core
        .dispatch(Command::Navigate {
            tab,
            url: url.into(),
        })
        .unwrap();
}

fn ask(site: &str) -> PermissionPrompt {
    PermissionPrompt::Ask { site: site.into() }
}

fn url_of(b: &Browser, tab: TabId) -> String {
    b.core
        .snapshot()
        .tab(tab)
        .and_then(|t| t.url.clone())
        .unwrap_or_default()
}

/// The request comes from the page the tab shows.
fn prompt(b: &Browser, tab: TabId, p: Permission) -> PermissionPrompt {
    b.core.permission_prompt(tab, p, &url_of(b, tab)).unwrap()
}

fn answer(
    b: &mut Browser,
    tab: TabId,
    p: Permission,
    site: &str,
    a: PermissionAnswer,
) -> Result<bool, Error> {
    let page = url_of(b, tab);
    b.core.answer_permission(tab, p, &page, site, a)
}

#[test]
fn a_new_site_asks_and_names_the_site_in_the_address_bar() {
    let mut b = browser();
    let t = open(&mut b, "https://www.Meet.example/room/1", false);
    for p in Permission::ALL {
        assert_eq!(prompt(&b, t, p), ask("meet.example"));
    }
}

#[test]
fn always_and_never_are_remembered_for_the_site_only() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    let granted = answer(
        &mut b,
        t,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    assert!(granted);
    let granted = answer(
        &mut b,
        t,
        Permission::Location,
        "meet.example",
        PermissionAnswer::Never,
    )
    .unwrap();
    assert!(!granted);
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Allow);
    assert_eq!(prompt(&b, t, Permission::Location), PermissionPrompt::Block);
    assert_eq!(prompt(&b, t, Permission::Microphone), ask("meet.example"));

    // Another tab on the same site gets the same answers; another site asks.
    let other = open(&mut b, "https://meet.example/other", false);
    assert_eq!(
        prompt(&b, other, Permission::Camera),
        PermissionPrompt::Allow
    );
    navigate(&mut b, other, "https://maps.example/");
    assert_eq!(prompt(&b, other, Permission::Camera), ask("maps.example"));

    assert_eq!(b.core.permission_sites(), vec!["meet.example".to_owned()]);
    assert_eq!(
        b.core.site_permissions("meet.example"),
        vec![
            (Permission::Camera, PermissionChoice::Allow),
            (Permission::Location, PermissionChoice::Block),
        ]
    );
}

#[test]
fn allow_once_grants_without_remembering() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    assert!(
        answer(
            &mut b,
            t,
            Permission::Microphone,
            "meet.example",
            PermissionAnswer::AllowOnce
        )
        .unwrap()
    );
    assert_eq!(prompt(&b, t, Permission::Microphone), ask("meet.example"));
    assert!(b.core.permission_sites().is_empty());
}

#[test]
fn not_now_stops_the_page_from_nagging_until_the_tab_leaves_the_site() {
    let mut b = browser();
    let t = open(&mut b, "https://news.example/", false);
    assert!(
        !answer(
            &mut b,
            t,
            Permission::Notifications,
            "news.example",
            PermissionAnswer::NotNow
        )
        .unwrap()
    );
    // Asking again in the same visit is refused quietly.
    assert_eq!(
        prompt(&b, t, Permission::Notifications),
        PermissionPrompt::Block
    );
    navigate(&mut b, t, "https://news.example/story");
    assert_eq!(
        prompt(&b, t, Permission::Notifications),
        PermissionPrompt::Block
    );
    // Other permissions and other tabs still ask.
    assert_eq!(prompt(&b, t, Permission::Location), ask("news.example"));
    let other = open(&mut b, "https://news.example/", false);
    assert_eq!(
        prompt(&b, other, Permission::Notifications),
        ask("news.example")
    );
    // Leaving the site forgets the "not now", so a later visit may ask.
    navigate(&mut b, t, "https://elsewhere.example/");
    navigate(&mut b, t, "https://news.example/");
    assert_eq!(
        prompt(&b, t, Permission::Notifications),
        ask("news.example")
    );
    assert!(b.core.permission_sites().is_empty());
}

#[test]
fn not_now_is_also_forgotten_when_the_engine_reports_a_new_site() {
    let mut b = browser();
    let t = open(&mut b, "https://news.example/", false);
    answer(
        &mut b,
        t,
        Permission::Camera,
        "news.example",
        PermissionAnswer::NotNow,
    )
    .unwrap();
    // A redirect or a link the page followed.
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://elsewhere.example/".into(),
    });
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab: t,
        url: "https://news.example/".into(),
    });
    assert_eq!(prompt(&b, t, Permission::Camera), ask("news.example"));
}

#[test]
fn an_answer_for_a_site_the_tab_has_left_is_refused_and_not_remembered() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    assert_eq!(prompt(&b, t, Permission::Camera), ask("meet.example"));
    // The page navigated while the prompt was up.
    navigate(&mut b, t, "https://evil.example/");
    assert_eq!(
        answer(
            &mut b,
            t,
            Permission::Camera,
            "meet.example",
            PermissionAnswer::AllowAlways
        ),
        Err(Error::PermissionSiteChanged)
    );
    assert!(b.core.permission_sites().is_empty());
    assert_eq!(prompt(&b, t, Permission::Camera), ask("evil.example"));
}

#[test]
fn plain_http_and_error_pages_never_get_powerful_features() {
    let mut b = browser();
    b.core
        .set_policy(PrivacyPolicy {
            https_only: false,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let t = open(&mut b, "http://plain.example/", false);
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Block);
    assert_eq!(
        answer(
            &mut b,
            t,
            Permission::Camera,
            "plain.example",
            PermissionAnswer::AllowAlways
        ),
        Err(Error::PermissionSiteChanged)
    );
    // Pages on this device count as secure, as in every engine.
    let local = open(&mut b, "http://localhost:8080/", false);
    assert_eq!(prompt(&b, local, Permission::Camera), ask("localhost"));

    let failed = open(&mut b, "https://down.example/", false);
    b.core.handle_engine_event(EngineEvent::LoadStarted(failed));
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab: failed,
        error: LoadError::Offline,
    });
    assert_eq!(
        prompt(&b, failed, Permission::Location),
        PermissionPrompt::Block
    );
}

#[test]
fn private_tabs_keep_answers_in_memory_until_the_private_session_ends() {
    let mut b = browser();
    let p = open(&mut b, "https://meet.example/", true);
    answer(
        &mut b,
        p,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    assert_eq!(prompt(&b, p, Permission::Camera), PermissionPrompt::Allow);
    // Not visible to normal tabs, not listed, not exported.
    let n = open(&mut b, "https://meet.example/", false);
    assert_eq!(prompt(&b, n, Permission::Camera), ask("meet.example"));
    assert!(b.core.permission_sites().is_empty());
    let exported = b.core.export_settings();
    assert!(
        !String::from_utf8(exported)
            .unwrap()
            .contains("meet.example"),
        "a private answer was exported"
    );
    // Normal answers do not leak into private tabs either.
    answer(
        &mut b,
        n,
        Permission::Location,
        "meet.example",
        PermissionAnswer::Never,
    )
    .unwrap();
    assert_eq!(prompt(&b, p, Permission::Location), ask("meet.example"));

    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let p2 = open(&mut b, "https://meet.example/", true);
    assert_eq!(prompt(&b, p2, Permission::Camera), ask("meet.example"));
}

#[test]
fn private_tabs_never_get_notifications() {
    let mut b = browser();
    let p = open(&mut b, "https://news.example/", true);
    assert_eq!(
        prompt(&b, p, Permission::Notifications),
        PermissionPrompt::Block
    );
    // Even a normal-tab Allow does not reach private tabs.
    let n = open(&mut b, "https://news.example/", false);
    answer(
        &mut b,
        n,
        Permission::Notifications,
        "news.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    assert_eq!(
        prompt(&b, p, Permission::Notifications),
        PermissionPrompt::Block
    );
}

#[test]
fn burn_forgets_every_answer() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    answer(
        &mut b,
        t,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    let p = open(&mut b, "https://maps.example/", true);
    answer(
        &mut b,
        p,
        Permission::Location,
        "maps.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    b.core.burn().unwrap();
    assert!(b.core.permission_sites().is_empty());
    assert!(b.core.settings().site_permissions.is_empty());
    let t = open(&mut b, "https://meet.example/", false);
    assert_eq!(prompt(&b, t, Permission::Camera), ask("meet.example"));
    let p = open(&mut b, "https://maps.example/", true);
    assert_eq!(prompt(&b, p, Permission::Location), ask("maps.example"));
}

#[test]
fn clear_on_exit_forgets_every_answer() {
    let mut b = browser();
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    let t = open(&mut b, "https://meet.example/", false);
    answer(
        &mut b,
        t,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    b.core.on_exit();
    assert!(b.core.permission_sites().is_empty());
}

#[test]
fn the_site_settings_screen_changes_and_resets_answers() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Block)
        .unwrap();
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Block);
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Allow)
        .unwrap();
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Allow);
    b.core.forget_site_permissions("meet.example");
    assert_eq!(prompt(&b, t, Permission::Camera), ask("meet.example"));
    assert!(
        b.core
            .set_site_permission("Not A Host", Permission::Camera, PermissionChoice::Allow)
            .is_err()
    );
}

#[test]
fn permissions_travel_with_exported_settings() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    answer(
        &mut b,
        t,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    let bytes = b.core.export_settings();
    let decoded = Settings::from_bytes(&bytes).unwrap();
    // Shells confirm before importing a file that allows anything.
    assert!(decoded.site_permissions.allows_any());

    let mut other = browser();
    other.core.import_settings(&bytes).unwrap();
    let t = open(&mut other, "https://meet.example/", false);
    assert_eq!(
        prompt(&other, t, Permission::Camera),
        PermissionPrompt::Allow
    );
}

#[test]
fn a_failed_import_keeps_the_current_permissions() {
    let mut b = browser();
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Block)
        .unwrap();
    let bad = br#"{"version":1,"site_permissions":{"a.test":{"camera":"maybe"}}}"#;
    assert!(b.core.import_settings(bad).is_err());
    assert_eq!(b.core.permission_sites(), vec!["meet.example".to_owned()]);
}

#[test]
fn unknown_tabs_are_errors_not_panics() {
    let mut b = browser();
    assert!(
        b.core
            .permission_prompt(TabId(999), Permission::Camera, "https://a.test/")
            .is_err()
    );
    assert!(
        answer(
            &mut b,
            TabId(999),
            Permission::Camera,
            "a.test",
            PermissionAnswer::AllowOnce
        )
        .is_err()
    );
}

#[test]
fn reset_permissions_leaves_private_answers_to_the_private_session() {
    let mut b = browser();
    let p = open(&mut b, "https://meet.example/", true);
    answer(
        &mut b,
        p,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::AllowAlways,
    )
    .unwrap();
    // The settings screen only lists normal-tab answers; resetting there
    // does not reach into the private session, which ends on its own.
    b.core.forget_site_permissions("meet.example");
    assert_eq!(prompt(&b, p, Permission::Camera), PermissionPrompt::Allow);
    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let p = open(&mut b, "https://meet.example/", true);
    assert_eq!(prompt(&b, p, Permission::Camera), ask("meet.example"));
}
