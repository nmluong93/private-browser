//! Session save and restore.
//!
//! Only normal tabs are saved: private tabs leave no trace. Restored tabs
//! are placeholders; only the focused one is loaded, so startup stays fast
//! however many tabs were open.

use pb_privacy::validate_page_url;
use pb_state::{BrowserState, Command, MAX_TABS, RestoredTab, sanitize_title};
use serde_json::{Value, json};

use crate::settings::check_version;
use crate::{Core, DataError, Error};

/// Largest session file accepted.
pub const MAX_SESSION_BYTES: usize = 8 * 1024 * 1024;

impl Core {
    /// The open normal tabs, in order, as bytes to save. Private tabs and
    /// tabs without a page are left out.
    pub fn export_session(&self) -> Vec<u8> {
        let mut active = Value::Null;
        let mut tabs = Vec::with_capacity(self.state.tabs().len());
        for tab in self.state.tabs() {
            let Some(url) = tab.url.as_deref().filter(|_| !tab.private) else {
                continue;
            };
            if Some(tab.id) == self.state.active() {
                active = json!(tabs.len());
            }
            let mut entry = json!({ "url": url, "title": tab.title });
            if tab.pinned {
                // Only when set, so sessions stay small and older readers
                // see the same shape.
                entry["pinned"] = Value::Bool(true);
            }
            if let Some(day) = self.tab_use.day(tab.id) {
                // The day it was last used, for closing inactive tabs
                // (ADR 0024).
                entry["used"] = json!(day);
            }
            tabs.push(entry);
        }
        // Protection counts travel with the session (ADR 0023).
        json!({ "version": 1, "active": active, "tabs": tabs, "stats": self.stats.to_json() })
            .to_string()
            .into_bytes()
    }

    /// Add the tabs saved by [`export_session`](Self::export_session) after
    /// the open ones and focus the tab that was focused. Entries with an
    /// unusable URL are skipped; at most [`MAX_TABS`] tabs are kept open.
    pub fn restore_session(&mut self, bytes: &[u8]) -> Result<BrowserState, Error> {
        let (tabs, active, stats) = decode(bytes)?;
        let before: std::collections::HashSet<_> = self.state.tabs().iter().map(|t| t.id).collect();
        // Damaged counts are dropped, never the tabs with them.
        let stats = stats.and_then(|v| self.stats.restored(&v));
        let room = MAX_TABS.saturating_sub(self.state.tabs().len());
        let mut kept = Vec::with_capacity(tabs.len().min(room));
        let mut used_days = Vec::with_capacity(tabs.len().min(room));
        let mut focus = None;
        for (i, tab) in tabs.into_iter().enumerate() {
            if kept.len() == room {
                break;
            }
            // Saved URLs are prepared under the current policy; one that no
            // longer passes is skipped, not fatal.
            let Some((mut tab, used)) = tab else { continue };
            match self.prepare_stored(&tab.url) {
                Ok(url) => tab.url = url,
                Err(_) => continue,
            }
            if active == Some(i) {
                focus = Some(kept.len());
            }
            used_days.push((tab.url.clone(), used));
            kept.push(tab);
        }
        let snap = self.dispatch(Command::RestoreTabs {
            tabs: kept,
            active: focus,
        })?;
        if let Some(stats) = stats {
            self.stats = stats;
        }
        // Match restored tabs to their saved days in order (this relies on
        // `RestoreTabs` keeping the saved tab order); a tab whose
        // address differs (never, for a session this core wrote) keeps
        // the default.
        let new_tabs = snap.tabs().iter().filter(|t| !before.contains(&t.id));
        for (t, (url, used)) in new_tabs.zip(used_days) {
            if let Some(day) = used
                && t.url.as_deref() == Some(url.as_str())
            {
                self.tab_use.set(t.id, day);
            }
        }
        // The shown tab is in use now, whatever its saved day.
        self.tab_use.touch(snap.active(), self.stats.today());
        Ok(snap)
    }
}

type Decoded = (
    Vec<Option<(RestoredTab, Option<u32>)>>,
    Option<usize>,
    Option<Value>,
);

fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    if bytes.len() > MAX_SESSION_BYTES {
        return Err(DataError::TooLarge.into());
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| DataError::Malformed)?;
    let root = root.as_object().ok_or(DataError::Malformed)?;
    check_version(root)?;
    let active = match root.get("active") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(DataError::Malformed)?,
        ),
    };
    let entries = root
        .get("tabs")
        .and_then(Value::as_array)
        .ok_or(DataError::Malformed)?;
    let tabs = entries
        .iter()
        .map(|e| {
            let e = e.as_object().ok_or(DataError::Malformed)?;
            let url = e
                .get("url")
                .and_then(Value::as_str)
                .ok_or(DataError::Malformed)?;
            let title = match e.get("title") {
                None | Some(Value::Null) => None,
                Some(t) => sanitize_title(t.as_str().ok_or(DataError::Malformed)?),
            };
            let pinned = match e.get("pinned") {
                None | Some(Value::Null) => false,
                Some(p) => p.as_bool().ok_or(DataError::Malformed)?,
            };
            let used = match e.get("used") {
                None | Some(Value::Null) => None,
                Some(d) => Some(
                    d.as_u64()
                        .and_then(|d| u32::try_from(d).ok())
                        .ok_or(DataError::Malformed)?,
                ),
            };
            Ok(validate_page_url(url).map(|url| (RestoredTab { url, title, pinned }, used)))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok((tabs, active, root.get("stats").cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_skips_unusable_urls_and_cleans_titles() {
        let bytes = br#"{"version":1,"active":1,"tabs":[
            {"url":"javascript:alert(1)","title":"x"},
            {"url":"https://a.test/","title":" A\u202e "},
            {"url":"https://b.test/"}
        ]}"#;
        let (tabs, active, _) = decode(bytes).unwrap();
        assert_eq!(active, Some(1));
        assert!(tabs[0].is_none());
        let a = &tabs[1].as_ref().unwrap().0;
        assert_eq!(a.url, "https://a.test/");
        assert_eq!(a.title.as_deref(), Some("A"));
        assert_eq!(tabs[2].as_ref().unwrap().0.title, None);
    }

    #[test]
    fn malformed_sessions_are_rejected() {
        for bad in [
            &b"{}"[..],
            br#"{"version":1}"#,
            br#"{"version":1,"tabs":{}}"#,
            br#"{"version":1,"tabs":[{"title":"no url"}]}"#,
            br#"{"version":1,"tabs":[],"active":-1}"#,
            br#"{"version":1,"tabs":[{"url":"https://a.test/","title":5}]}"#,
            br#"{"version":1,"tabs":[{"url":"https://a.test/","pinned":"yes"}]}"#,
        ] {
            assert!(decode(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        let big = vec![b' '; MAX_SESSION_BYTES + 1];
        assert_eq!(decode(&big).err(), Some(Error::Data(DataError::TooLarge)));
    }
}
