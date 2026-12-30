//! Settings export and import: privacy policy and per-site shields.
//!
//! The format is versioned JSON. Imported bytes are untrusted (a file the
//! user picked, or a sync blob): size is bounded, every field is type
//! checked, and a missing field takes its most private default.

use pb_privacy::{
    HistoryRetention, Permission, PermissionChoice, PrivacyPolicy, SearchEngine, SitePermissions,
    SiteZoom, TabRetention,
};
use pb_shields::SiteExceptions;
use serde_json::{Map, Value, json};

use crate::{Core, DataError, Error, Theme};

/// Largest settings file accepted.
pub const MAX_SETTINGS_BYTES: usize = 256 * 1024;
const VERSION: u64 = 1;

/// Settings decoded from an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Privacy policy.
    pub policy: PrivacyPolicy,
    /// Sites with shields turned off.
    pub site_exceptions: SiteExceptions,
    /// Remembered permission answers from normal tabs (ADR 0015).
    pub site_permissions: SitePermissions,
    /// Page zoom per site from normal tabs (ADR 0026).
    pub site_zoom: SiteZoom,
    /// Light, dark or like the device.
    pub theme: Theme,
}

impl Settings {
    /// Encode as versioned JSON.
    pub fn to_bytes(&self) -> Vec<u8> {
        let p = &self.policy;
        let value = json!({
            "version": VERSION,
            "privacy": {
                "https_only": p.https_only,
                "block_third_party_cookies": p.block_third_party_cookies,
                "send_gpc": p.send_gpc,
                "strip_tracking_params": p.strip_tracking_params,
                "search_engine": p.search_engine.id(),
                "hide_cookie_banners": p.hide_cookie_banners,
                "block_fingerprinting": p.block_fingerprinting,
                "clear_on_exit": p.clear_on_exit,
                "history_retention": p.history_retention.id(),
                "close_inactive_tabs": p.close_inactive_tabs.id(),
            },
            "shields_off_sites": self.site_exceptions.hosts(),
            "site_permissions": permissions_json(&self.site_permissions),
            "site_zoom": self
                .site_zoom
                .iter()
                .map(|(s, z)| (s.to_owned(), Value::from(z)))
                .collect::<Map<_, _>>(),
            "theme": self.theme.id(),
        });
        value.to_string().into_bytes()
    }

    /// Decode bytes from [`to_bytes`](Self::to_bytes).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_SETTINGS_BYTES {
            return Err(DataError::TooLarge.into());
        }
        let root: Value = serde_json::from_slice(bytes).map_err(|_| DataError::Malformed)?;
        let root = root.as_object().ok_or(DataError::Malformed)?;
        check_version(root)?;
        let defaults = PrivacyPolicy::default();
        let policy = match root.get("privacy") {
            None => defaults,
            Some(v) => {
                let p = v.as_object().ok_or(DataError::Malformed)?;
                PrivacyPolicy {
                    https_only: flag(p, "https_only", defaults.https_only)?,
                    block_third_party_cookies: flag(
                        p,
                        "block_third_party_cookies",
                        defaults.block_third_party_cookies,
                    )?,
                    send_gpc: flag(p, "send_gpc", defaults.send_gpc)?,
                    strip_tracking_params: flag(
                        p,
                        "strip_tracking_params",
                        defaults.strip_tracking_params,
                    )?,
                    hide_cookie_banners: flag(
                        p,
                        "hide_cookie_banners",
                        defaults.hide_cookie_banners,
                    )?,
                    block_fingerprinting: flag(
                        p,
                        "block_fingerprinting",
                        defaults.block_fingerprinting,
                    )?,
                    clear_on_exit: flag(p, "clear_on_exit", defaults.clear_on_exit)?,
                    search_engine: match p.get("search_engine") {
                        None => defaults.search_engine,
                        Some(v) => v
                            .as_str()
                            .and_then(SearchEngine::from_id)
                            .ok_or(DataError::Malformed)?,
                    },
                    history_retention: match p.get("history_retention") {
                        None => defaults.history_retention,
                        Some(v) => v
                            .as_str()
                            .and_then(HistoryRetention::from_id)
                            .ok_or(DataError::Malformed)?,
                    },
                    close_inactive_tabs: match p.get("close_inactive_tabs") {
                        None => defaults.close_inactive_tabs,
                        Some(v) => v
                            .as_str()
                            .and_then(TabRetention::from_id)
                            .ok_or(DataError::Malformed)?,
                    },
                }
            }
        };
        let site_exceptions = match root.get("shields_off_sites") {
            None => SiteExceptions::new(),
            Some(v) => {
                let hosts = v.as_array().ok_or(DataError::Malformed)?;
                let hosts = hosts
                    .iter()
                    .map(|h| h.as_str().ok_or(DataError::Malformed))
                    .collect::<Result<Vec<_>, _>>()?;
                SiteExceptions::from_hosts(hosts)?
            }
        };
        let site_permissions = match root.get("site_permissions") {
            None => SitePermissions::new(),
            Some(v) => permissions_from_json(v)?,
        };
        let site_zoom = match root.get("site_zoom") {
            None => SiteZoom::new(),
            Some(v) => zoom_from_json(v)?,
        };
        let theme = match root.get("theme") {
            None => Theme::default(),
            Some(v) => v
                .as_str()
                .and_then(Theme::from_id)
                .ok_or(DataError::Malformed)?,
        };
        Ok(Self {
            policy,
            site_exceptions,
            site_permissions,
            site_zoom,
            theme,
        })
    }
}

/// `{"site": {"camera": "allow", ...}, ...}`.
fn permissions_json(p: &SitePermissions) -> Value {
    let sites = p
        .sites()
        .map(|site| {
            let answers = p
                .for_site(site)
                .into_iter()
                .map(|(perm, choice)| (perm.id().to_owned(), Value::from(choice.id())))
                .collect::<Map<_, _>>();
            (site.to_owned(), Value::Object(answers))
        })
        .collect::<Map<_, _>>();
    Value::Object(sites)
}

/// Untrusted: every site, permission and answer is checked, and the site
/// count is bounded by [`SitePermissions::set`].
fn permissions_from_json(v: &Value) -> Result<SitePermissions, Error> {
    let sites = v.as_object().ok_or(DataError::Malformed)?;
    let mut out = SitePermissions::new();
    for (site, answers) in sites {
        let answers = answers.as_object().ok_or(DataError::Malformed)?;
        for (perm, choice) in answers {
            let perm = Permission::from_id(perm).ok_or(DataError::Malformed)?;
            let choice = choice
                .as_str()
                .and_then(PermissionChoice::from_id)
                .ok_or(DataError::Malformed)?;
            out.set(site, perm, choice)
                .map_err(|_| DataError::Malformed)?;
        }
    }
    Ok(out)
}

/// `{"site": 125, ...}`. Untrusted: every site and level is checked, and
/// the site count is bounded by [`SiteZoom::set`].
fn zoom_from_json(v: &Value) -> Result<SiteZoom, Error> {
    let sites = v.as_object().ok_or(DataError::Malformed)?;
    let mut out = SiteZoom::new();
    for (site, zoom) in sites {
        let zoom = zoom
            .as_u64()
            .and_then(|z| u16::try_from(z).ok())
            .ok_or(DataError::Malformed)?;
        out.set(site, zoom).map_err(|_| DataError::Malformed)?;
    }
    Ok(out)
}

pub(crate) fn check_version(root: &Map<String, Value>) -> Result<(), Error> {
    match root.get("version").and_then(Value::as_u64) {
        Some(VERSION) => Ok(()),
        Some(_) => Err(DataError::UnsupportedVersion.into()),
        None => Err(DataError::Malformed.into()),
    }
}

fn flag(map: &Map<String, Value>, key: &str, default: bool) -> Result<bool, Error> {
    match map.get(key) {
        None => Ok(default),
        Some(v) => Ok(v.as_bool().ok_or(DataError::Malformed)?),
    }
}

impl Core {
    /// The current settings.
    pub fn settings(&self) -> Settings {
        Settings {
            policy: self.policy,
            site_exceptions: self.exceptions.clone(),
            site_permissions: self.permissions.saved.clone(),
            site_zoom: self.zoom.saved.clone(),
            theme: self.theme,
        }
    }

    /// Settings as bytes for a backup file or sync.
    pub fn export_settings(&self) -> Vec<u8> {
        self.settings().to_bytes()
    }

    /// Apply settings from [`export_settings`](Self::export_settings).
    /// Nothing changes unless the whole file is valid and the engine
    /// accepts it.
    ///
    /// Imported data may turn privacy protections off. Shells decode it
    /// with [`Settings::from_bytes`] first and, when
    /// [`PrivacyPolicy::is_weaker_than`] the current policy, ask the user
    /// before importing (privacy rule 3: weakening needs opt-in). When
    /// [`PrivacyPolicy::shortens_history_retention`] is true, they confirm
    /// too: the next expiry deletes history for good. When the file's
    /// [`Settings::site_permissions`] allow anything
    /// ([`SitePermissions::allows_any`]), they show the sites first, since
    /// those sites would get the camera or location without asking.
    /// Imported permissions replace the current ones.
    pub fn import_settings(&mut self, bytes: &[u8]) -> Result<Settings, Error> {
        let settings = Settings::from_bytes(bytes)?;
        let old_exceptions = self.exceptions.clone();
        // Exceptions first: `set_site_exceptions` is atomic, and the policy
        // change is the last step that can fail.
        self.set_site_exceptions(settings.site_exceptions.clone())?;
        if let Err(e) = self.set_policy(settings.policy) {
            self.set_site_exceptions(old_exceptions)?;
            return Err(e);
        }
        self.permissions.saved = settings.site_permissions.clone();
        self.zoom.saved = settings.site_zoom.clone();
        self.theme = settings.theme;
        // Open normal tabs show the imported zoom.
        let tabs: Vec<_> = self
            .state
            .tabs()
            .iter()
            .filter(|t| !t.private)
            .map(|t| t.id)
            .collect();
        for tab in tabs {
            // Best effort: the tab shows the zoom on its next page.
            let _ = self.sync_zoom(tab);
        }
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Settings {
        Settings {
            policy: PrivacyPolicy {
                https_only: false,
                search_engine: SearchEngine::Mojeek,
                ..PrivacyPolicy::default()
            },
            site_exceptions: SiteExceptions::from_hosts(["a.test", "b.test"]).unwrap(),
            site_permissions: SitePermissions::new(),
            site_zoom: SiteZoom::new(),
            theme: Theme::Dark,
        }
    }

    #[test]
    fn theme_round_trips_and_older_files_follow_the_device() {
        let bytes = sample().to_bytes();
        assert_eq!(Settings::from_bytes(&bytes).unwrap().theme, Theme::Dark);
        let old = Settings::from_bytes(br#"{"version":1}"#).unwrap();
        assert_eq!(old.theme, Theme::System);
        for bad in [r#""sepia""#, "1", "null"] {
            let file = format!(r#"{{"version":1,"theme":{bad}}}"#);
            assert!(Settings::from_bytes(file.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn site_permissions_round_trip() {
        let mut s = sample();
        s.site_permissions
            .set("meet.test", Permission::Camera, PermissionChoice::Allow)
            .unwrap();
        s.site_permissions
            .set(
                "meet.test",
                Permission::Notifications,
                PermissionChoice::Block,
            )
            .unwrap();
        s.site_permissions
            .set("maps.test", Permission::Location, PermissionChoice::Allow)
            .unwrap();
        assert_eq!(Settings::from_bytes(&s.to_bytes()).unwrap(), s);
        // Files from before permissions existed import with none.
        let old = br#"{"version":1}"#;
        assert!(
            Settings::from_bytes(old)
                .unwrap()
                .site_permissions
                .is_empty()
        );
    }

    #[test]
    fn malformed_site_permissions_are_rejected() {
        for bad in [
            r#"{"version":1,"site_permissions":[]}"#,
            r#"{"version":1,"site_permissions":{"a.test":"allow"}}"#,
            r#"{"version":1,"site_permissions":{"a.test":{"midi":"allow"}}}"#,
            r#"{"version":1,"site_permissions":{"a.test":{"camera":"maybe"}}}"#,
            r#"{"version":1,"site_permissions":{"a.test":{"camera":true}}}"#,
            r#"{"version":1,"site_permissions":{"A Test":{"camera":"allow"}}}"#,
        ] {
            assert!(Settings::from_bytes(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn too_many_permission_sites_are_rejected() {
        let sites = (0..=pb_privacy::MAX_PERMISSION_SITES)
            .map(|i| format!(r#""s{i}.test":{{"camera":"block"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let file = format!(r#"{{"version":1,"site_permissions":{{{sites}}}}}"#);
        assert!(file.len() < MAX_SETTINGS_BYTES);
        assert!(Settings::from_bytes(file.as_bytes()).is_err());
    }

    #[test]
    fn settings_round_trip() {
        let s = sample();
        assert_eq!(Settings::from_bytes(&s.to_bytes()).unwrap(), s);
    }

    #[test]
    fn cookie_banner_and_clear_on_exit_settings_round_trip() {
        let mut s = sample();
        s.policy.hide_cookie_banners = false;
        s.policy.clear_on_exit = true;
        s.policy.block_fingerprinting = false;
        assert_eq!(Settings::from_bytes(&s.to_bytes()).unwrap(), s);
        // Files from before these settings get the defaults.
        let old = br#"{"version":1,"privacy":{"https_only":true}}"#;
        let p = Settings::from_bytes(old).unwrap().policy;
        assert!(p.hide_cookie_banners && p.block_fingerprinting && !p.clear_on_exit);
    }

    #[test]
    fn history_retention_round_trips_and_defaults_for_older_files() {
        for r in HistoryRetention::ALL {
            let mut s = sample();
            s.policy.history_retention = r;
            assert_eq!(Settings::from_bytes(&s.to_bytes()).unwrap(), s);
        }
        let old = br#"{"version":1,"privacy":{}}"#;
        assert_eq!(
            Settings::from_bytes(old).unwrap().policy.history_retention,
            HistoryRetention::ThreeMonths
        );
        for bad in [
            &br#"{"version":1,"privacy":{"history_retention":"10y"}}"#[..],
            br#"{"version":1,"privacy":{"history_retention":30}}"#,
        ] {
            assert_eq!(
                Settings::from_bytes(bad),
                Err(Error::Data(DataError::Malformed))
            );
        }
    }

    #[test]
    fn missing_fields_take_the_most_private_default() {
        let s = Settings::from_bytes(br#"{"version":1,"privacy":{}}"#).unwrap();
        assert_eq!(s.policy, PrivacyPolicy::default());
        assert!(s.site_exceptions.is_empty());
    }

    #[test]
    fn malformed_settings_are_rejected() {
        for bad in [
            &b"not json"[..],
            br#"[]"#,
            br#"{"privacy":{}}"#,
            br#"{"version":1,"privacy":{"send_gpc":"yes"}}"#,
            br#"{"version":1,"privacy":{"search_engine":"tracker-search"}}"#,
            br#"{"version":1,"shields_off_sites":[1]}"#,
            br#"{"version":1,"shields_off_sites":"a.test"}"#,
        ] {
            assert_eq!(
                Settings::from_bytes(bad),
                Err(Error::Data(DataError::Malformed)),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        assert_eq!(
            Settings::from_bytes(br#"{"version":1,"shields_off_sites":["Not A Host"]}"#),
            Err(Error::Shields(pb_shields::Error::InvalidHost))
        );
    }

    #[test]
    fn newer_versions_and_oversized_files_are_rejected() {
        assert_eq!(
            Settings::from_bytes(br#"{"version":2}"#),
            Err(Error::Data(DataError::UnsupportedVersion))
        );
        let big = vec![b' '; MAX_SETTINGS_BYTES + 1];
        assert_eq!(
            Settings::from_bytes(&big),
            Err(Error::Data(DataError::TooLarge))
        );
    }
}
