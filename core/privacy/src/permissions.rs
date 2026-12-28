//! Site permissions: the user's remembered answers to "allow this site to
//! use the camera?" and the like (ADR 0015).
//!
//! Sites are keyed by [`site_host`](crate::site_host). The list is a
//! record of sites the user visited, so it is bounded, never printed, and
//! erased by Burn.

use std::collections::BTreeMap;

use crate::Error;

/// Most sites with remembered answers.
pub const MAX_PERMISSION_SITES: usize = 1024;
const MAX_HOST_BYTES: usize = 253;

/// A powerful feature a page can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Permission {
    /// The camera.
    Camera,
    /// The microphone.
    Microphone,
    /// The device's location.
    Location,
    /// Showing notifications, which can arrive after the page is closed.
    Notifications,
}

impl Permission {
    /// Every permission, in a stable order.
    pub const ALL: [Permission; 4] = [
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::Notifications,
    ];

    /// Stable identifier for settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
        }
    }

    /// Parse an identifier from [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// A remembered answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionChoice {
    /// Always allow on this site.
    Allow,
    /// Never allow, and do not ask again.
    Block,
}

impl PermissionChoice {
    /// Stable identifier for settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }

    /// Parse an identifier from [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "allow" => Some(Self::Allow),
            "block" => Some(Self::Block),
            _ => None,
        }
    }
}

type Choices = [Option<PermissionChoice>; Permission::ALL.len()];

/// Remembered answers per site. Lookups are O(log sites).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SitePermissions {
    sites: BTreeMap<String, Choices>,
}

impl SitePermissions {
    /// No remembered answers.
    pub fn new() -> Self {
        Self::default()
    }

    /// The remembered answer for `permission` on `site`, if any.
    pub fn get(&self, site: &str, permission: Permission) -> Option<PermissionChoice> {
        self.sites.get(site).and_then(|c| c[permission.index()])
    }

    /// Remember `choice` for `permission` on `site`. Fails for a
    /// malformed host or when [`MAX_PERMISSION_SITES`] sites are already
    /// remembered (forgetting old answers silently could turn a Block
    /// back into a question).
    pub fn set(
        &mut self,
        site: &str,
        permission: Permission,
        choice: PermissionChoice,
    ) -> Result<(), Error> {
        if !valid_host(site) {
            return Err(Error::InvalidUrl);
        }
        if !self.sites.contains_key(site) && self.sites.len() >= MAX_PERMISSION_SITES {
            return Err(Error::TooManySites);
        }
        self.sites.entry(site.to_owned()).or_default()[permission.index()] = Some(choice);
        Ok(())
    }

    /// Forget every answer for `site` ("reset permissions").
    pub fn forget_site(&mut self, site: &str) {
        self.sites.remove(site);
    }

    /// The remembered answers for `site`, in [`Permission::ALL`] order.
    pub fn for_site(&self, site: &str) -> Vec<(Permission, PermissionChoice)> {
        let Some(choices) = self.sites.get(site) else {
            return Vec::new();
        };
        Permission::ALL
            .into_iter()
            .filter_map(|p| choices[p.index()].map(|c| (p, c)))
            .collect()
    }

    /// Sites with remembered answers, sorted.
    pub fn sites(&self) -> impl Iterator<Item = &str> {
        self.sites.keys().map(String::as_str)
    }

    /// Number of sites with remembered answers.
    pub fn len(&self) -> usize {
        self.sites.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }

    /// Whether any site is allowed anything. Shells confirm with the user
    /// before importing such a file.
    pub fn allows_any(&self) -> bool {
        self.sites
            .values()
            .any(|c| c.contains(&Some(PermissionChoice::Allow)))
    }
}

// Sites are browsing history: print the count only.
impl std::fmt::Debug for SitePermissions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SitePermissions({} sites)", self.sites.len())
    }
}

/// A host as [`site_host`](crate::site_host) produces it: lowercase
/// letters, digits, `-`, `_` and `.`, or a bracketed IPv6 address.
pub(crate) fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST_BYTES
        && host.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'-' | b'_' | b'.' | b'[' | b']' | b':')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site_host;

    #[test]
    fn answers_are_remembered_per_site_and_permission() {
        let mut p = SitePermissions::new();
        p.set("meet.test", Permission::Camera, PermissionChoice::Allow)
            .unwrap();
        p.set("meet.test", Permission::Location, PermissionChoice::Block)
            .unwrap();
        assert_eq!(
            p.get("meet.test", Permission::Camera),
            Some(PermissionChoice::Allow)
        );
        assert_eq!(p.get("meet.test", Permission::Microphone), None);
        assert_eq!(p.get("other.test", Permission::Camera), None);
        assert_eq!(
            p.for_site("meet.test"),
            vec![
                (Permission::Camera, PermissionChoice::Allow),
                (Permission::Location, PermissionChoice::Block),
            ]
        );
        assert!(p.allows_any());
        p.forget_site("meet.test");
        assert!(p.is_empty() && !p.allows_any());
    }

    #[test]
    fn the_site_count_is_bounded_without_forgetting_old_answers() {
        let mut p = SitePermissions::new();
        for i in 0..MAX_PERMISSION_SITES {
            p.set(
                &format!("s{i}.test"),
                Permission::Camera,
                PermissionChoice::Block,
            )
            .unwrap();
        }
        assert_eq!(
            p.set("new.test", Permission::Camera, PermissionChoice::Block),
            Err(Error::TooManySites)
        );
        // A known site can still change its answers.
        p.set("s0.test", Permission::Location, PermissionChoice::Block)
            .unwrap();
        assert_eq!(
            p.get("s0.test", Permission::Camera),
            Some(PermissionChoice::Block)
        );
    }

    #[test]
    fn only_hosts_like_site_host_output_are_accepted() {
        let mut p = SitePermissions::new();
        for bad in ["", "Bad.Test", "a b", "a/b", "a".repeat(254).as_str()] {
            assert!(
                p.set(bad, Permission::Camera, PermissionChoice::Allow)
                    .is_err(),
                "{bad}"
            );
        }
        for url in [
            "https://www.Meet.example/x",
            "https://[::1]:8443/",
            "https://192.168.1.1/",
        ] {
            let host = site_host(url).unwrap();
            p.set(&host, Permission::Camera, PermissionChoice::Allow)
                .unwrap();
        }
    }

    #[test]
    fn ids_round_trip() {
        for p in Permission::ALL {
            assert_eq!(Permission::from_id(p.id()), Some(p));
        }
        for c in [PermissionChoice::Allow, PermissionChoice::Block] {
            assert_eq!(PermissionChoice::from_id(c.id()), Some(c));
        }
        assert_eq!(Permission::from_id("midi"), None);
    }

    #[test]
    fn debug_output_hides_sites() {
        let mut p = SitePermissions::new();
        p.set("secret.test", Permission::Camera, PermissionChoice::Allow)
            .unwrap();
        assert_eq!(format!("{p:?}"), "SitePermissions(1 sites)");
    }
}
