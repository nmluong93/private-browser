//! Opt-in site breakage reports (ADR 0009): what the user sees and, only
//! if they confirm, what the shell sends. The core builds the report and
//! never sends anything itself.
//!
//! A report holds the site (host only: no path, query, title or cookies),
//! what went wrong as one of a few kinds, and the shields settings that
//! help reproduce it. No identifier, history or device detail is included.

use std::fmt;

use pb_ports::TabId;
use pb_privacy::site_host;
use serde_json::json;

use crate::{Core, Error};

/// Report format version, sent with every report.
pub const REPORT_VERSION: u32 = 1;
/// Longest app version string accepted.
pub const MAX_APP_VERSION_BYTES: usize = 32;

/// What the user says is wrong with the site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakageKind {
    /// Parts of the page are missing or out of place.
    Layout,
    /// Video or audio does not play.
    Media,
    /// Signing in or a form does not work.
    SignIn,
    /// Paying or checking out does not work.
    Checkout,
    /// Anything else.
    Other,
}

impl BreakageKind {
    /// Stable id used in the report.
    pub fn id(self) -> &'static str {
        match self {
            Self::Layout => "layout",
            Self::Media => "media",
            Self::SignIn => "sign-in",
            Self::Checkout => "checkout",
            Self::Other => "other",
        }
    }
}

/// A breakage report for the user to review before sending.
#[derive(Clone, PartialEq, Eq)]
pub struct BreakageReport {
    site: String,
    body: Vec<u8>,
}

impl BreakageReport {
    /// The site the report is about, to show the user.
    pub fn site(&self) -> &str {
        &self.site
    }

    /// The exact bytes to send (JSON), to show the user before they
    /// confirm. Send these and nothing else.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

// The site is browsing data; keep it out of logs.
impl fmt::Debug for BreakageReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BreakageReport")
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl Core {
    /// Build a breakage report for the site in `tab`. `app_version` is the
    /// shell's version (letters, digits, `.`, `-`, `+`; at most
    /// [`MAX_APP_VERSION_BYTES`]).
    ///
    /// Private tabs cannot report ([`Error::PrivateTab`]): a report sends a
    /// site out of the device, which a private tab promises not to.
    pub fn breakage_report(
        &self,
        tab: TabId,
        kind: BreakageKind,
        app_version: &str,
    ) -> Result<BreakageReport, Error> {
        if !valid_version(app_version) {
            return Err(Error::InvalidInput);
        }
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if t.private {
            return Err(Error::PrivateTab);
        }
        let site = t
            .url
            .as_deref()
            .and_then(site_host)
            .ok_or(Error::NotAWebPage)?;
        let shields_on = !self.exceptions.covers_host(&site);
        let strategy = match self.shields {
            pb_shields::BlockingStrategy::PerRequest => "per-request",
            pb_shields::BlockingStrategy::Declarative(_) => "declarative",
        };
        let body = json!({
            "version": REPORT_VERSION,
            "site": site,
            "kind": kind.id(),
            "app_version": app_version,
            "shields": {
                "on": shields_on,
                "strategy": strategy,
                "rules_version": self.rules_version,
                "cookie_banners": self.rules_cookie_banners,
                "fingerprinting": self.policy.block_fingerprinting,
            },
        });
        Ok(BreakageReport {
            body: body.to_string().into_bytes(),
            site,
        })
    }
}

fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= MAX_APP_VERSION_BYTES
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_versions_are_checked() {
        assert!(valid_version("1.2.3-beta+4"));
        for bad in ["", "1.0 (x)", "1.0\n", &"9".repeat(33), "1.0/../x"] {
            assert!(!valid_version(bad), "{bad:?}");
        }
    }

    #[test]
    fn kinds_have_stable_ids() {
        let ids: Vec<_> = [
            BreakageKind::Layout,
            BreakageKind::Media,
            BreakageKind::SignIn,
            BreakageKind::Checkout,
            BreakageKind::Other,
        ]
        .map(BreakageKind::id)
        .to_vec();
        assert_eq!(ids, ["layout", "media", "sign-in", "checkout", "other"]);
    }
}
