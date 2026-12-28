//! Site permissions through the bindings, as a shell's permission
//! callback and site settings screen would use them (ADR 0015).

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{
    BrowserCommand, BrowserCore, BrowserError, PermissionAnswerKind, PermissionChoiceKind,
    PermissionKind, PermissionPromptInfo, SitePermissionInfo, default_policy,
};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

fn core() -> Arc<BrowserCore> {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    BrowserCore::new(
        Arc::new(EngineFake(engine)),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap()
}

fn open(core: &BrowserCore, url: &str, private: bool) -> u64 {
    core.dispatch(BrowserCommand::OpenTab {
        url: Some(url.into()),
        private,
    })
    .unwrap()
    .active
    .unwrap()
}

#[test]
fn a_shell_asks_remembers_and_lists_permissions() {
    let core = core();
    let tab = open(&core, "https://meet.example/", false);
    let PermissionPromptInfo::Ask { site } =
        core.permission_prompt(tab, PermissionKind::Camera).unwrap()
    else {
        panic!("expected a prompt");
    };
    assert_eq!(site, "meet.example");
    assert!(
        core.answer_permission(
            tab,
            PermissionKind::Camera,
            site.clone(),
            PermissionAnswerKind::AllowAlways
        )
        .unwrap()
    );
    assert_eq!(
        core.permission_prompt(tab, PermissionKind::Camera).unwrap(),
        PermissionPromptInfo::Allow
    );
    assert_eq!(core.permission_sites(), vec![site.clone()]);
    assert_eq!(
        core.site_permissions(site.clone()),
        vec![SitePermissionInfo {
            permission: PermissionKind::Camera,
            choice: PermissionChoiceKind::Allow,
        }]
    );
    core.set_site_permission(
        site.clone(),
        PermissionKind::Camera,
        PermissionChoiceKind::Block,
    )
    .unwrap();
    assert_eq!(
        core.permission_prompt(tab, PermissionKind::Camera).unwrap(),
        PermissionPromptInfo::Block
    );
    core.forget_site_permissions(site);
    assert!(core.permission_sites().is_empty());
}

#[test]
fn stale_answers_and_private_notifications_arrive_as_typed_codes() {
    let core = core();
    let tab = open(&core, "https://meet.example/", false);
    assert_eq!(
        core.answer_permission(
            tab,
            PermissionKind::Camera,
            "other.example".into(),
            PermissionAnswerKind::AllowAlways
        ),
        Err(BrowserError::PermissionSiteChanged)
    );
    let private = open(&core, "https://news.example/", true);
    assert_eq!(
        core.permission_prompt(private, PermissionKind::Notifications)
            .unwrap(),
        PermissionPromptInfo::Block
    );
    assert_eq!(
        core.set_site_permission(
            "Bad Host".into(),
            PermissionKind::Camera,
            PermissionChoiceKind::Allow
        ),
        Err(BrowserError::InvalidUrl)
    );
}
