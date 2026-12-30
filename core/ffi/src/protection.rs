#![forbid(unsafe_code)]
//! Fingerprinting protection and opt-in breakage reports (ADR 0009).

use std::sync::Arc;

use pb_api::{self as api, TabId};

use crate::data::{PlatformAdapter, PlatformBridge};
use crate::{BrowserCore, BrowserError};

/// What the document-start script applies on one page.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct FingerprintPlanInfo {
    /// 32 bytes seeding canvas, audio and WebGL noise for this site.
    pub seed: Vec<u8>,
    /// `navigator.hardwareConcurrency` to report.
    pub hardware_concurrency: u8,
    /// `navigator.deviceMemory` to report, where the engine has it.
    pub device_memory_gb: u8,
}

// The seed identifies the session to the site; keep it out of logs.
impl std::fmt::Debug for FingerprintPlanInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FingerprintPlanInfo")
            .field("hardware_concurrency", &self.hardware_concurrency)
            .finish_non_exhaustive()
    }
}

/// What the user says is wrong with a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BreakageKindInfo {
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

impl From<BreakageKindInfo> for api::BreakageKind {
    fn from(k: BreakageKindInfo) -> Self {
        match k {
            BreakageKindInfo::Layout => Self::Layout,
            BreakageKindInfo::Media => Self::Media,
            BreakageKindInfo::SignIn => Self::SignIn,
            BreakageKindInfo::Checkout => Self::Checkout,
            BreakageKindInfo::Other => Self::Other,
        }
    }
}

/// A report to show the user; send `body` only after they confirm.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BreakageReportInfo {
    /// The site, to show the user.
    pub site: String,
    /// The exact JSON to send.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for BreakageReportInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BreakageReportInfo")
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[uniffi::export]
impl BrowserCore {
    /// The address to load instead of `url` in `tab` when tracking
    /// parameters come off it (built-in and filter-list `$removeparam`
    /// rules, ADR 0017), or `None` to let the navigation go on. Call from
    /// the engine's main-frame navigation callback for GET loads the core
    /// did not start (links, redirects), never for form submissions,
    /// back/forward or reload. On `Some`, cancel and dispatch `NavigateFromPage`
    /// with the clean address in the same tab. `source_url` is the page
    /// navigated from, or empty. A site that redirects back, or a page
    /// sending itself to a tracked form of its own address, is let
    /// through. Never report the cancelled navigation as `LoadFinished`
    /// or `LoadFailed`.
    pub fn clean_link(&self, tab: u64, url: String, source_url: String) -> Option<String> {
        self.lock().clean_link(TabId(tab), &url, &source_url)
    }

    /// Scriptlet script for a document, or an empty string (ADR 0012):
    /// `frame_url` is the document (the page itself, or a frame in it) and
    /// `top_url` the tab's page, which decides whether shields are off.
    /// Run it in the document's own JavaScript world at document start,
    /// before its scripts. Call from the navigation callback; it locks the
    /// core.
    pub fn page_script(&self, top_url: String, frame_url: String) -> String {
        self.lock().page_script(&top_url, &frame_url)
    }

    /// Start fingerprinting protection with fresh session keys. Call once
    /// at launch, before `on_launch` and before any page loads.
    pub fn start_fingerprinting(
        &self,
        platform: Arc<dyn PlatformAdapter>,
    ) -> Result<(), BrowserError> {
        Ok(self
            .lock()
            .start_fingerprinting(&PlatformBridge(platform))?)
    }

    /// The plan for the top-level page `top_level_url` about to load in
    /// `tab`; apply it to every frame of that page. `None` when the
    /// protection does not apply there.
    pub fn fingerprint_plan(
        &self,
        tab: u64,
        top_level_url: String,
    ) -> Result<Option<FingerprintPlanInfo>, BrowserError> {
        Ok(self
            .lock()
            .fingerprint_plan(TabId(tab), &top_level_url)?
            .map(|p| FingerprintPlanInfo {
                seed: p.seed.to_vec(),
                hardware_concurrency: p.hardware_concurrency,
                device_memory_gb: p.device_memory_gb,
            }))
    }

    /// A breakage report for the site in `tab`, for the user to review.
    pub fn breakage_report(
        &self,
        tab: u64,
        kind: BreakageKindInfo,
        app_version: String,
    ) -> Result<BreakageReportInfo, BrowserError> {
        let r = self
            .lock()
            .breakage_report(TabId(tab), kind.into(), &app_version)?;
        Ok(BreakageReportInfo {
            site: r.site().to_owned(),
            body: r.body().to_vec(),
        })
    }
}
