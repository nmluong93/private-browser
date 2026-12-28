#![forbid(unsafe_code)]
//! Site permissions for camera, microphone, location and notifications
//! (ADR 0015).

use pb_api::{self as api, TabId};

use crate::{BrowserCore, BrowserError};

/// A powerful feature a page asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PermissionKind {
    /// The camera.
    Camera,
    /// The microphone.
    Microphone,
    /// The device's location.
    Location,
    /// Notifications.
    Notifications,
}

impl From<PermissionKind> for api::Permission {
    fn from(p: PermissionKind) -> Self {
        match p {
            PermissionKind::Camera => Self::Camera,
            PermissionKind::Microphone => Self::Microphone,
            PermissionKind::Location => Self::Location,
            PermissionKind::Notifications => Self::Notifications,
        }
    }
}

impl From<api::Permission> for PermissionKind {
    fn from(p: api::Permission) -> Self {
        match p {
            api::Permission::Camera => Self::Camera,
            api::Permission::Microphone => Self::Microphone,
            api::Permission::Location => Self::Location,
            api::Permission::Notifications => Self::Notifications,
        }
    }
}

/// A remembered answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PermissionChoiceKind {
    /// Always allow on the site.
    Allow,
    /// Never allow on the site.
    Block,
}

impl From<PermissionChoiceKind> for api::PermissionChoice {
    fn from(c: PermissionChoiceKind) -> Self {
        match c {
            PermissionChoiceKind::Allow => Self::Allow,
            PermissionChoiceKind::Block => Self::Block,
        }
    }
}

impl From<api::PermissionChoice> for PermissionChoiceKind {
    fn from(c: api::PermissionChoice) -> Self {
        match c {
            api::PermissionChoice::Allow => Self::Allow,
            api::PermissionChoice::Block => Self::Block,
        }
    }
}

/// The user's answer to a prompt. "Allow once" and "Not now" are the
/// prompt's plain buttons; neither is highlighted over "Not now".
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PermissionAnswerKind {
    /// Allow this time only.
    AllowOnce,
    /// Allow on this site from now on.
    AllowAlways,
    /// Refuse, and refuse quietly for the rest of the visit.
    NotNow,
    /// Never allow on this site.
    Never,
}

impl From<PermissionAnswerKind> for api::PermissionAnswer {
    fn from(a: PermissionAnswerKind) -> Self {
        match a {
            PermissionAnswerKind::AllowOnce => Self::AllowOnce,
            PermissionAnswerKind::AllowAlways => Self::AllowAlways,
            PermissionAnswerKind::NotNow => Self::NotNow,
            PermissionAnswerKind::Never => Self::Never,
        }
    }
}

/// What to do with a page's permission request.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PermissionPromptInfo {
    /// Grant without asking.
    Allow,
    /// Refuse without asking.
    Block,
    /// Ask, naming `site`; pass the same `site` to `answer_permission`.
    Ask {
        /// The site to name.
        site: String,
    },
}

// The site is browsing data: never print it.
impl std::fmt::Debug for PermissionPromptInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Allow => f.write_str("Allow"),
            Self::Block => f.write_str("Block"),
            Self::Ask { .. } => f.write_str("Ask"),
        }
    }
}

impl From<api::PermissionPrompt> for PermissionPromptInfo {
    fn from(p: api::PermissionPrompt) -> Self {
        match p {
            api::PermissionPrompt::Allow => Self::Allow,
            api::PermissionPrompt::Block => Self::Block,
            api::PermissionPrompt::Ask { site } => Self::Ask { site },
        }
    }
}

/// One remembered answer, for the site settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SitePermissionInfo {
    /// The feature.
    pub permission: PermissionKind,
    /// The answer.
    pub choice: PermissionChoiceKind,
}

/// A site that a settings file would allow features on.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SiteAllowInfo {
    /// The site.
    pub site: String,
    /// What it would be allowed.
    pub permissions: Vec<PermissionKind>,
}

// The site is browsing data: never print it.
impl std::fmt::Debug for SiteAllowInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SiteAllowInfo({} permissions)", self.permissions.len())
    }
}

#[uniffi::export]
impl BrowserCore {
    /// A page in `tab` asked for `permission`. Call from the engine's
    /// permission callback with `page_url`, the committed URL of the
    /// tab's top-level document that asks (also for a frame's request);
    /// fast and never blocks.
    pub fn permission_prompt(
        &self,
        tab: u64,
        permission: PermissionKind,
        page_url: String,
    ) -> Result<PermissionPromptInfo, BrowserError> {
        Ok(self
            .lock()
            .permission_prompt(TabId(tab), permission.into(), &page_url)?
            .into())
    }

    /// Record the user's answer; returns whether to grant the request.
    /// On `PermissionSiteChanged`, refuse it.
    pub fn answer_permission(
        &self,
        tab: u64,
        permission: PermissionKind,
        page_url: String,
        site: String,
        answer: PermissionAnswerKind,
    ) -> Result<bool, BrowserError> {
        Ok(self.lock().answer_permission(
            TabId(tab),
            permission.into(),
            &page_url,
            &site,
            answer.into(),
        )?)
    }

    /// What importing these settings would allow without asking: each
    /// site and the permissions it would get. When not empty, the shell
    /// lists them and asks the user before `import_settings`.
    pub fn settings_allowed_permissions(
        &self,
        bytes: Vec<u8>,
    ) -> Result<Vec<SiteAllowInfo>, BrowserError> {
        let settings = api::Settings::from_bytes(&bytes)?;
        let p = &settings.site_permissions;
        Ok(p.sites()
            .filter_map(|site| {
                let permissions: Vec<PermissionKind> = p
                    .for_site(site)
                    .into_iter()
                    .filter(|(_, c)| *c == api::PermissionChoice::Allow)
                    .map(|(perm, _)| perm.into())
                    .collect();
                (!permissions.is_empty()).then(|| SiteAllowInfo {
                    site: site.to_owned(),
                    permissions,
                })
            })
            .collect())
    }

    /// Sites with remembered answers, sorted.
    pub fn permission_sites(&self) -> Vec<String> {
        self.lock().permission_sites()
    }

    /// Remembered answers for `site`.
    pub fn site_permissions(&self, site: String) -> Vec<SitePermissionInfo> {
        self.lock()
            .site_permissions(&site)
            .into_iter()
            .map(|(p, c)| SitePermissionInfo {
                permission: p.into(),
                choice: c.into(),
            })
            .collect()
    }

    /// Change a remembered answer from the site settings screen.
    pub fn set_site_permission(
        &self,
        site: String,
        permission: PermissionKind,
        choice: PermissionChoiceKind,
    ) -> Result<(), BrowserError> {
        Ok(self
            .lock()
            .set_site_permission(&site, permission.into(), choice.into())?)
    }

    /// Forget every answer for `site`.
    pub fn forget_site_permissions(&self, site: String) {
        self.lock().forget_site_permissions(&site);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_both_ways() {
        for p in api::Permission::ALL {
            assert_eq!(api::Permission::from(PermissionKind::from(p)), p);
        }
        for c in [api::PermissionChoice::Allow, api::PermissionChoice::Block] {
            assert_eq!(
                api::PermissionChoice::from(PermissionChoiceKind::from(c)),
                c
            );
        }
    }

    #[test]
    fn allow_info_debug_hides_the_site() {
        let a = SiteAllowInfo {
            site: "secret.test".into(),
            permissions: vec![PermissionKind::Camera],
        };
        assert_eq!(format!("{a:?}"), "SiteAllowInfo(1 permissions)");
    }

    #[test]
    fn prompt_debug_hides_the_site() {
        let p = PermissionPromptInfo::Ask {
            site: "secret.test".into(),
        };
        assert_eq!(format!("{p:?}"), "Ask");
    }
}
