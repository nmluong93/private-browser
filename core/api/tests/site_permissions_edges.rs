//! Site permissions edge cases (ADR 0015): navigations in flight, stale
//! answers, limits and failed burns, against fake ports.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, Error, Permission, PermissionAnswer, PermissionChoice, PermissionPrompt,
    PrivacyPolicy, TabId,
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
fn regression_the_old_page_cannot_use_the_next_sites_grants_while_navigating() {
    let mut b = browser();
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Allow)
        .unwrap();
    let t = open(&mut b, "https://evil.example/", false);
    // The user starts going to meet.example: the tab shows the new address
    // at once, but the old page still runs and asks for the camera.
    navigate(&mut b, t, "https://meet.example/");
    let old_page = "https://evil.example/";
    assert_eq!(
        b.core
            .permission_prompt(t, Permission::Camera, old_page)
            .unwrap(),
        PermissionPrompt::Block
    );
    assert_eq!(
        b.core.answer_permission(
            t,
            Permission::Camera,
            old_page,
            "meet.example",
            PermissionAnswer::AllowOnce
        ),
        Err(Error::PermissionSiteChanged)
    );
    // Once meet.example's page asks, it gets its grant.
    assert_eq!(
        b.core
            .permission_prompt(t, Permission::Camera, "https://meet.example/")
            .unwrap(),
        PermissionPrompt::Allow
    );
    // An engine-reported plain-HTTP page never widens anything.
    assert_eq!(
        b.core
            .permission_prompt(t, Permission::Camera, "http://meet.example/")
            .unwrap(),
        PermissionPrompt::Block
    );
}

#[test]
fn regression_private_tabs_cannot_be_granted_notifications_by_an_answer() {
    let mut b = browser();
    let p = open(&mut b, "https://news.example/", true);
    for a in [PermissionAnswer::AllowOnce, PermissionAnswer::AllowAlways] {
        assert!(!answer(&mut b, p, Permission::Notifications, "news.example", a).unwrap());
    }
    assert_eq!(
        prompt(&b, p, Permission::Notifications),
        PermissionPrompt::Block
    );
}

#[test]
fn allow_once_does_not_override_a_block_set_while_the_prompt_was_up() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    assert_eq!(prompt(&b, t, Permission::Camera), ask("meet.example"));
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Block)
        .unwrap();
    assert!(
        !answer(
            &mut b,
            t,
            Permission::Camera,
            "meet.example",
            PermissionAnswer::AllowOnce
        )
        .unwrap()
    );
}

#[test]
fn reset_permissions_also_ends_not_now() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    answer(
        &mut b,
        t,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::NotNow,
    )
    .unwrap();
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Block);
    b.core.forget_site_permissions("meet.example");
    assert_eq!(prompt(&b, t, Permission::Camera), ask("meet.example"));
}

#[test]
fn never_at_the_site_limit_still_stops_this_visits_prompts() {
    let mut b = browser();
    for i in 0..pb_api::MAX_PERMISSION_SITES {
        b.core
            .set_site_permission(
                &format!("s{i}.test"),
                Permission::Camera,
                PermissionChoice::Block,
            )
            .unwrap();
    }
    let t = open(&mut b, "https://meet.example/", false);
    assert!(
        answer(
            &mut b,
            t,
            Permission::Camera,
            "meet.example",
            PermissionAnswer::Never
        )
        .is_err()
    );
    assert_eq!(prompt(&b, t, Permission::Camera), PermissionPrompt::Block);
}

#[test]
fn not_now_in_a_private_tab_ends_with_the_private_session() {
    let mut b = browser();
    let p = open(&mut b, "https://meet.example/", true);
    answer(
        &mut b,
        p,
        Permission::Camera,
        "meet.example",
        PermissionAnswer::NotNow,
    )
    .unwrap();
    assert_eq!(prompt(&b, p, Permission::Camera), PermissionPrompt::Block);
    assert!(b.core.permission_sites().is_empty());
    b.core.dispatch(Command::CloseAllPrivateTabs).unwrap();
    let p = open(&mut b, "https://meet.example/", true);
    assert_eq!(prompt(&b, p, Permission::Camera), ask("meet.example"));
}

#[test]
fn clear_on_exit_forgets_answers_even_when_the_engine_fails_and_asks_to_resave_settings() {
    let kind = EngineKind::PerRequest;
    let engine = FakeEngine::with_failing_clears(caps(kind));
    let mut b = Browser::new(kind, engine);
    b.core
        .set_policy(PrivacyPolicy {
            clear_on_exit: true,
            ..PrivacyPolicy::default()
        })
        .unwrap();
    b.core
        .set_site_permission("meet.example", Permission::Camera, PermissionChoice::Allow)
        .unwrap();
    let plan = b.core.on_exit();
    assert!(!plan.website_data_cleared);
    assert!(plan.save_settings);
    assert!(b.core.permission_sites().is_empty());
    assert!(b.core.settings().site_permissions.is_empty());
}
