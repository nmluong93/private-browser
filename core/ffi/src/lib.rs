//! Swift and Kotlin bindings for the Private Browser core, generated with
//! UniFFI (ADR 0005).
//!
//! This crate only converts types and forwards calls to `pb-api`; all
//! logic stays in the core. It is the one crate allowed to contain
//! `unsafe`, and only in code UniFFI generates: every hand-written module
//! starts with `#![forbid(unsafe_code)]`.

uniffi::setup_scaffolding!();

mod adapters;
mod address_bar;
mod appearance;
mod bookmarks;
mod browser;
mod commands;
mod data;
mod error;
mod find;
mod forget;
mod hijack;
mod history;
mod lifecycle;
mod load_errors;
mod permissions;
mod protection;
mod requests;
mod sealed;
mod stats;
mod tabs;
mod types;
mod videos;
mod zoom;

pub use adapters::{EngineAdapter, ShieldsAdapter};
pub use address_bar::{AddressBarInfo, AddressRowInfo};
pub use appearance::ThemeKind;
pub use bookmarks::{BookmarkFolderInfo, ImportSummaryInfo};
pub use browser::{BrowserCore, CompiledRules, PageCosmetics, RequestMatcher};
pub use commands::BrowserCommand;
pub use data::{
    BookmarkInfo, BrowserData, HistoryEntryInfo, HistoryUpdateInfo, PlatformAdapter,
    SecureStoreAdapter, SuggestionInfo,
};
pub use error::{AdapterError, BrowserError};
pub use find::{FindRequestInfo, max_find_query_chars};
pub use forget::{display_host, registrable_domain};
pub use hijack::{OverlayInfo, TapInfo};
pub use history::{HistoryRangeKind, HistoryRetentionKind};
pub use lifecycle::{ExitPlanInfo, ForgetPlanInfo, LaunchInfo};
pub use load_errors::{ErrorActionKind, ErrorPageInfo, LoadErrorKind, SiteGuard};
pub use permissions::{
    PermissionAnswerKind, PermissionChoiceKind, PermissionKind, PermissionPromptInfo,
    SiteAllowInfo, SitePermissionInfo,
};
pub use protection::{BreakageKindInfo, BreakageReportInfo, FingerprintPlanInfo};
pub use requests::RequestDecision;
pub use sealed::{FileSealer, SealedFileKind, is_sealed_file};
pub use stats::ProtectionStatsInfo;
pub use tabs::{ClosedTabInfo, TabRetentionKind};
pub use types::{
    AddressKind, BlockingKind, BrowserSnapshot, EngineCapabilitiesInfo, EngineEventInfo,
    EnginePrivacyInfo, FindInfo, PolicyInfo, ResourceKind, RuleFormatKind, SearchEngineKind,
    ShieldsStatusInfo, TabInfo, default_policy,
};
pub use videos::{
    ContainerKind, FoundVideo, MediaKindInfo, PieceInfo, PlanInfo, PlaylistBody, QualityInfo,
    VideoError, VideoManifest, VideoRequestInfo, max_manifest_bytes,
};
pub use zoom::{SiteZoomInfo, zoom_levels};
