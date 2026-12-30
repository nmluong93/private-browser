//! Site permissions: what the shell does when a page asks for the camera,
//! microphone, location or notifications (ADR 0015).
//!
//! The core decides from the tab it knows, never from an origin the engine
//! reports: the prompt always names the site the user sees in the address
//! bar. Remembered answers from normal tabs are part of the settings
//! export; answers from private tabs live in memory until the private
//! session ends. Burn forgets both.

use std::collections::VecDeque;

use pb_ports::TabId;
use pb_privacy::{Permission, PermissionChoice, SitePermissions, site_host};
use pb_state::{BrowserState, Tab};

use crate::{Core, Error};

/// Most "not now" answers remembered, so a page that asks again in the
/// same visit is refused quietly instead of nagging (UX rule 5).
const MAX_DISMISSALS: usize = 64;

/// What the shell does with a page's permission request.
#[derive(Clone, PartialEq, Eq)]
pub enum PermissionPrompt {
    /// Grant it without asking: the user allowed it for this site.
    Allow,
    /// Refuse it without asking: the user blocked it, said "not now" in
    /// this visit, or the page cannot have it (not HTTPS, an error page,
    /// or notifications in a private tab).
    Block,
    /// Ask the user, naming `site`, then call
    /// [`Core::answer_permission`] with the same `site`.
    Ask {
        /// The site to name in the prompt.
        site: String,
    },
}

// The site is browsing data: never print it.
impl std::fmt::Debug for PermissionPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Allow => f.write_str("Allow"),
            Self::Block => f.write_str("Block"),
            Self::Ask { .. } => f.write_str("Ask"),
        }
    }
}

/// The user's answer to a permission prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionAnswer {
    /// Allow this time only; ask again on the next visit.
    AllowOnce,
    /// Allow on this site from now on.
    AllowAlways,
    /// Not now: refuse, and refuse quietly if the page asks again before
    /// the tab leaves the site.
    NotNow,
    /// Never allow on this site, and stop asking.
    Never,
}

/// Remembered answers and recent "not now"s.
#[derive(Default)]
pub(crate) struct Permissions {
    /// From normal tabs; exported with the settings.
    pub(crate) saved: SitePermissions,
    /// From private tabs; never saved.
    private: SitePermissions,
    /// "Not now" per tab, permission and site, oldest first.
    dismissed: VecDeque<(TabId, Permission, String)>,
}

impl Permissions {
    fn answers(&self, private: bool) -> &SitePermissions {
        if private { &self.private } else { &self.saved }
    }

    fn answers_mut(&mut self, private: bool) -> &mut SitePermissions {
        if private {
            &mut self.private
        } else {
            &mut self.saved
        }
    }

    /// Forget every answer, saved or private, and every quiet refusal for
    /// sites `on_site` picks. Returns whether saved answers changed.
    pub(crate) fn forget_sites(&mut self, on_site: impl Fn(&str) -> bool) -> bool {
        let saved: Vec<String> = self
            .saved
            .sites()
            .filter(|s| on_site(s))
            .map(str::to_owned)
            .collect();
        let private: Vec<String> = self
            .private
            .sites()
            .filter(|s| on_site(s))
            .map(str::to_owned)
            .collect();
        for s in &saved {
            self.saved.forget_site(s);
        }
        for s in &private {
            self.private.forget_site(s);
        }
        self.dismissed.retain(|(_, _, s)| !on_site(s));
        !saved.is_empty()
    }

    /// "Reset permissions" also ends any quiet refusal for the site.
    fn forget_site(&mut self, site: &str) {
        self.saved.forget_site(site);
        self.dismissed.retain(|(_, _, s)| s != site);
    }

    fn dismissed(&self, tab: TabId, permission: Permission, site: &str) -> bool {
        self.dismissed
            .iter()
            .any(|(t, p, s)| *t == tab && *p == permission && s == site)
    }

    fn dismiss(&mut self, tab: TabId, permission: Permission, site: String) {
        if self.dismissed(tab, permission, &site) {
            return;
        }
        if self.dismissed.len() >= MAX_DISMISSALS {
            self.dismissed.pop_front();
        }
        self.dismissed.push_back((tab, permission, site));
    }

    /// Drop "not now"s for closed tabs and tabs now on another site.
    pub(crate) fn prune(&mut self, state: &BrowserState) {
        if self.dismissed.is_empty() {
            return;
        }
        self.dismissed.retain(|(tab, _, site)| {
            state
                .tab(*tab)
                .and_then(|t| t.url.as_deref())
                .and_then(site_host)
                .is_some_and(|s| s == *site)
        });
    }

    /// The private session ended: forget its answers.
    pub(crate) fn forget_private(&mut self) {
        self.private = SitePermissions::new();
    }

    /// Forget everything (Burn).
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Whether browsers give this page powerful features: HTTPS, or a page on
/// this device. Engines enforce the same rule; this keeps the prompt from
/// ever showing for a page that could not use the answer.
fn secure_context(url: &str) -> bool {
    if url.starts_with("https:") {
        return true;
    }
    url.starts_with("http:")
        && site_host(url).is_some_and(|h| matches!(h.as_str(), "localhost" | "127.0.0.1" | "[::1]"))
}

/// The site whose permissions apply to `page_url` in `tab`, or `None`
/// when the page may not use powerful features: an error page, a page
/// that is not secure, or a page that is not the tab's current site.
///
/// The tab's URL changes as soon as the user starts a navigation, while
/// the old page still runs, so the page the engine last showed must be on
/// the same site, and `page_url` (the requesting top-level document, from
/// the engine) only narrows the answer, so the old page never gets the
/// new site's permissions, and an engine-reported URL never widens it.
fn tab_site(tab: &Tab, page_url: &str) -> Option<String> {
    if tab.load_error.is_some() || !secure_context(page_url) {
        return None;
    }
    let url = tab.url.as_deref()?;
    if !secure_context(url) {
        return None;
    }
    let site = site_host(url)?;
    if let Some(page) = tab.page_url()
        && site_host(page?)? != site
    {
        return None;
    }
    (site_host(page_url)? == site).then_some(site)
}

fn refused_in_private(tab: &Tab, permission: Permission) -> bool {
    // Notifications arrive after the page closes; a private session
    // must not leave a way to reach the user later.
    tab.private && permission == Permission::Notifications
}

impl Core {
    /// The page in `tab` asked for `permission`: grant, refuse or ask.
    /// `page_url` is the URL of the top-level document that is asking, as
    /// the engine reports it with the request (the main frame's committed
    /// URL, also for a request from an embedded frame). O(log sites +
    /// dismissals), both bounded.
    pub fn permission_prompt(
        &self,
        tab: TabId,
        permission: Permission,
        page_url: &str,
    ) -> Result<PermissionPrompt, Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if refused_in_private(t, permission) {
            return Ok(PermissionPrompt::Block);
        }
        let Some(site) = tab_site(t, page_url) else {
            return Ok(PermissionPrompt::Block);
        };
        Ok(
            match self.permissions.answers(t.private).get(&site, permission) {
                Some(PermissionChoice::Allow) => PermissionPrompt::Allow,
                Some(PermissionChoice::Block) => PermissionPrompt::Block,
                None if self.permissions.dismissed(tab, permission, &site) => {
                    PermissionPrompt::Block
                }
                None => PermissionPrompt::Ask { site },
            },
        )
    }

    /// Record the user's answer to the prompt
    /// [`permission_prompt`](Self::permission_prompt) returned for `site`,
    /// with the same `page_url`. Returns whether to grant the request now.
    ///
    /// Fails with [`Error::PermissionSiteChanged`] when the tab has left
    /// `site` since the prompt was shown: the shell refuses the request
    /// and nothing is remembered, so an answer never lands on a site the
    /// user did not see. Never grants notifications in a private tab.
    /// `AllowOnce` respects a Block set in settings while the prompt was
    /// up; `AllowAlways` is the newer explicit answer and replaces it.
    pub fn answer_permission(
        &mut self,
        tab: TabId,
        permission: Permission,
        page_url: &str,
        site: &str,
        answer: PermissionAnswer,
    ) -> Result<bool, Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if tab_site(t, page_url).as_deref() != Some(site) {
            return Err(Error::PermissionSiteChanged);
        }
        if refused_in_private(t, permission) {
            return Ok(false);
        }
        let private = t.private;
        let stored = self.permissions.answers(private).get(site, permission);
        match answer {
            PermissionAnswer::AllowOnce => Ok(stored != Some(PermissionChoice::Block)),
            PermissionAnswer::NotNow => {
                self.permissions.dismiss(tab, permission, site.to_owned());
                Ok(false)
            }
            PermissionAnswer::AllowAlways => {
                self.permissions.answers_mut(private).set(
                    site,
                    permission,
                    PermissionChoice::Allow,
                )?;
                Ok(true)
            }
            PermissionAnswer::Never => {
                // If the list is full, at least stop this visit's prompts.
                self.permissions.dismiss(tab, permission, site.to_owned());
                self.permissions.answers_mut(private).set(
                    site,
                    permission,
                    PermissionChoice::Block,
                )?;
                Ok(false)
            }
        }
    }

    /// Sites with remembered answers from normal tabs, sorted, for the
    /// site settings screen.
    pub fn permission_sites(&self) -> Vec<String> {
        self.permissions.saved.sites().map(str::to_owned).collect()
    }

    /// Remembered answers for `site` from normal tabs, in
    /// [`Permission::ALL`] order.
    pub fn site_permissions(&self, site: &str) -> Vec<(Permission, PermissionChoice)> {
        self.permissions.saved.for_site(site)
    }

    /// Change a remembered answer from the site settings screen. The
    /// engine keeps any camera or microphone stream already granted until
    /// the page reloads; shells stop it when an answer becomes Block.
    pub fn set_site_permission(
        &mut self,
        site: &str,
        permission: Permission,
        choice: PermissionChoice,
    ) -> Result<(), Error> {
        Ok(self.permissions.saved.set(site, permission, choice)?)
    }

    /// Forget every remembered answer for `site` ("Reset permissions").
    /// Answers from private tabs are left alone on purpose: they are in
    /// memory only, the settings screen does not list them, and they end
    /// with the private session.
    pub fn forget_site_permissions(&mut self, site: &str) {
        self.permissions.forget_site(site);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_this_device_are_secure_contexts() {
        assert!(secure_context("https://a.test/"));
        assert!(secure_context("http://localhost:8080/"));
        assert!(secure_context("http://127.0.0.1/"));
        assert!(secure_context("http://[::1]/"));
        assert!(!secure_context("http://a.test/"));
        assert!(!secure_context("http://localhost.evil.test/"));
        assert!(!secure_context("ftp://a.test/"));
    }

    #[test]
    fn not_now_is_bounded_and_not_duplicated() {
        let mut p = Permissions::default();
        for i in 0..(MAX_DISMISSALS as u64 + 10) {
            p.dismiss(TabId(i), Permission::Camera, "a.test".into());
            p.dismiss(TabId(i), Permission::Camera, "a.test".into());
        }
        assert_eq!(p.dismissed.len(), MAX_DISMISSALS);
        assert!(!p.dismissed(TabId(0), Permission::Camera, "a.test"));
        assert!(p.dismissed(
            TabId(MAX_DISMISSALS as u64 + 9),
            Permission::Camera,
            "a.test"
        ));
    }

    #[test]
    fn prompt_debug_hides_the_site() {
        let ask = PermissionPrompt::Ask {
            site: "secret.test".into(),
        };
        assert_eq!(format!("{ask:?}"), "Ask");
    }
}
