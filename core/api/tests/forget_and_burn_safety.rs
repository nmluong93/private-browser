//! "Forget this site" and the crash-safe Burn (ADR 0020), end to end
//! against fakes.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, EngineEvent, Error, LoadError, Permission, PermissionAnswer, PrivacyPolicy, TabId,
};
use pb_ports::fakes::{EngineCall, FakeEngine};
use support::{ALL_KINDS, Browser, EngineKind, caps};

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

fn always_allow_camera(b: &mut Browser, tab: TabId, site: &str) {
    let page = b.core.snapshot().tab(tab).unwrap().url.clone().unwrap();
    b.core
        .answer_permission(
            tab,
            Permission::Camera,
            &page,
            site,
            PermissionAnswer::AllowAlways,
        )
        .unwrap();
}

fn last_load(b: &Browser) -> Option<String> {
    b.engine.calls().into_iter().rev().find_map(|c| match c {
        EngineCall::Load(_, url) => Some(url),
        _ => None,
    })
}

#[test]
fn forgetting_a_site_clears_its_engine_data_on_every_engine() {
    for kind in ALL_KINDS {
        let mut b = Browser::new(kind, FakeEngine::with_capabilities(caps(kind)));
        let plan = b
            .core
            .forget_site("https://www.News.example/a?b=1")
            .unwrap();
        assert_eq!(plan.site, "news.example", "{kind:?}");
        assert!(
            b.engine
                .calls()
                .contains(&EngineCall::ClearSiteData("news.example".into())),
            "{kind:?}"
        );
    }
}

#[test]
fn forgetting_a_site_drops_its_permissions_and_subdomains_but_not_others() {
    let mut b = browser();
    let t = open(&mut b, "https://meet.example/", false);
    always_allow_camera(&mut b, t, "meet.example");
    let sub = open(&mut b, "https://eu.meet.example/", false);
    always_allow_camera(&mut b, sub, "eu.meet.example");
    let other = open(&mut b, "https://other.example/", false);
    always_allow_camera(&mut b, other, "other.example");
    let plan = b.core.forget_site("https://meet.example/x").unwrap();
    assert!(plan.save_settings);
    assert_eq!(b.core.permission_sites(), ["other.example"]);
    // Nothing left to save the second time.
    assert!(
        !b.core
            .forget_site("https://meet.example/")
            .unwrap()
            .save_settings
    );
}

#[test]
fn forgetting_a_site_drops_its_closed_tabs_and_unsaved_history() {
    let mut b = browser();
    let keep = open(&mut b, "https://keep.example/", false);
    let gone = open(&mut b, "https://news.example/story", false);
    b.core.handle_engine_event(EngineEvent::LoadFinished(gone));
    b.core.handle_engine_event(EngineEvent::LoadFinished(keep));
    b.core.dispatch(Command::CloseTab(gone)).unwrap();
    b.core.forget_site("https://news.example/").unwrap();
    assert!(!b.core.snapshot().can_reopen_closed_tab());
    let pending: Vec<String> = b
        .core
        .take_history_updates()
        .into_iter()
        .map(|u| u.url)
        .collect();
    assert_eq!(pending, ["https://keep.example/"]);
}

#[test]
fn forgetting_a_site_ends_its_plain_http_allowance() {
    let mut b = browser();
    let t = open(&mut b, "http://old.example/", false);
    b.core.handle_engine_event(EngineEvent::LoadStarted(t));
    b.core.handle_engine_event(EngineEvent::LoadFailed {
        tab: t,
        error: LoadError::ConnectionFailed,
    });
    b.core.continue_over_http(t).unwrap();
    open(&mut b, "http://old.example/b", false);
    assert_eq!(last_load(&b).as_deref(), Some("http://old.example/b"));
    b.core.forget_site("https://old.example/").unwrap();
    open(&mut b, "http://old.example/c", false);
    assert_eq!(last_load(&b).as_deref(), Some("https://old.example/c"));
}

#[test]
fn if_the_engine_cannot_forget_nothing_else_is_forgotten() {
    let kind = EngineKind::PerRequest;
    let mut b = Browser::new(kind, FakeEngine::with_failing_clears(caps(kind)));
    let t = open(&mut b, "https://meet.example/", false);
    always_allow_camera(&mut b, t, "meet.example");
    assert!(matches!(
        b.core.forget_site("https://meet.example/"),
        Err(Error::Port(_))
    ));
    assert_eq!(b.core.permission_sites(), ["meet.example"]);
}

#[test]
fn only_web_pages_have_a_site_to_forget() {
    let mut b = browser();
    for bad in ["about:blank", "file:///etc/passwd", "not a url", ""] {
        assert_eq!(b.core.forget_site(bad), Err(Error::NotAWebPage), "{bad:?}");
    }
    assert!(
        !b.engine
            .calls()
            .iter()
            .any(|c| matches!(c, EngineCall::ClearSiteData(_)))
    );
}

#[test]
fn an_unfinished_burn_burns_again_at_launch_and_restores_nothing() {
    let mut before = browser();
    open(&mut before, "https://secret.example/", false);
    let saved = before.core.export_session();

    let mut b = browser();
    let (snap, plan) = b.core.on_launch(Some(&saved), true).unwrap();
    assert!(snap.tabs().is_empty(), "burned tabs must not come back");
    assert!(plan.clear_history && plan.save_settings && plan.finish_burn);
    assert!(b.engine.calls().contains(&EngineCall::ClearWebsiteData));
}

#[test]
fn a_normal_launch_has_no_burn_to_finish() {
    let mut b = browser();
    let (_, plan) = b.core.on_launch(None, false).unwrap();
    assert!(!plan.finish_burn && !plan.clear_history);
    let policy = PrivacyPolicy {
        clear_on_exit: true,
        ..PrivacyPolicy::default()
    };
    b.core.set_policy(policy).unwrap();
    let (_, plan) = b.core.on_launch(None, false).unwrap();
    assert!(plan.clear_history && !plan.finish_burn);
}
