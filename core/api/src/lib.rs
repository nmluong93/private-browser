//! Public facade of the Private Browser core, used by every platform shell.
//!
//! It wires the domain crates together and executes state effects through
//! the engine port. Shells reach it only through `pb-ffi`, the thin UniFFI
//! layer over this crate that generates the Swift and Kotlin bindings
//! (ADR 0005).
//!
//! The public API follows semver; record every change in `CHANGELOG.md`.

mod address_bar;
mod appearance;
mod core;
mod error;
mod fingerprint;
mod forget;
mod https_fallback;
mod inactive;
mod lifecycle;
mod link_cleaning;
mod load_errors;
mod permissions;
mod recency;
mod report;
mod session;
mod settings;
mod shields;
mod site_guard;
mod stats;
mod videos;
mod zoom;

pub use crate::core::{Core, MAX_PENDING_HISTORY};
pub use address_bar::{AddressRow, AddressRows, MAX_SAVED_ROWS, MAX_TAB_ROWS};
pub use appearance::Theme;
pub use error::{DataError, Error};
pub use forget::{ForgetPlan, registrable_domain};
pub use lifecycle::{ExitPlan, LaunchPlan};
pub use load_errors::{ErrorAction, ErrorPage, MAX_HTTP_SITES};
pub use pb_data::Error as StoreError;
pub use pb_data::{
    Bookmark, BookmarkFolder, DataStore, FileSealer, FolderId, HistoryEntry, HistoryRange,
    HistoryUpdate, ImportSummary, MAX_BOOKMARKS, MAX_FOLDER_DEPTH, MAX_FOLDERS, MAX_HISTORY,
    MAX_IMPORT_BYTES, MAX_SEALED_BYTES, SealedKind, Suggestion,
};
pub use pb_media::Error as MediaError;
pub use pb_media::{
    ByteRange, Container, MAX_MANIFEST_BYTES, MAX_PIECES, Manifest, MediaKind, Piece, PieceKey,
    Plan, Quality,
};
pub use pb_ports::{
    EngineCapabilities, EngineEvent, EnginePort, EnginePrivacy, FindRequest, LoadError,
    PlatformPort, PortError, RuleFormat, RulePayload, SecureStore, ShieldsTarget, TabId,
};
pub use pb_privacy::Error as PrivacyError;
pub use pb_privacy::{
    AddressInput, DEFAULT_ZOOM, FingerprintPlan, HistoryRetention, MAX_PERMISSION_SITES,
    MAX_ZOOM_SITES, Permission, PermissionChoice, PrivacyPolicy, SearchEngine, SitePermissions,
    SiteZoom, TabRetention, ZOOM_LEVELS, display_host,
};
pub use pb_shields::Error as ShieldsError;
pub use pb_shields::{
    BlockingStrategy, Compiled, Decision, FilterList, Matcher, Overlay, RequestInfo, ResourceType,
    SharedMatcher, SiteExceptions, Tap, compile,
};
pub use pb_shields::{
    DangerousSites, ListCategory, MAX_BUNDLE_BYTES, MAX_COSMETIC_NAME_BYTES, MAX_COSMETIC_NAMES,
    MAX_LIST_BYTES, MAX_LISTS, MAX_PAGE_SCRIPT_BYTES, MAX_TRUSTED_KEYS, PageCosmetics, TrustedKeys,
    VerifiedBundle, bundle_body, bundle_signing_message, verify_bundle,
};
pub use pb_state::Error as StateError;
pub use pb_state::{
    BrowserState, Command, FindInPage, MAX_CLOSED_TABS, MAX_FIND_QUERY_CHARS, MAX_TABS,
    RecentlyClosed, RestoredTab, Tab,
};
pub use permissions::{PermissionAnswer, PermissionPrompt};
pub use recency::DEFAULT_LIVE_TABS;
pub use report::{BreakageKind, BreakageReport, MAX_APP_VERSION_BYTES, REPORT_VERSION};
pub use session::MAX_SESSION_BYTES;
pub use settings::{MAX_SETTINGS_BYTES, Settings};
pub use shields::{BundleRequest, CompiledBundle, ShieldsStatus, compile_bundle};
pub use site_guard::{MAX_OPENED_SITES, SiteGuard};
pub use stats::{ProtectionStats, STATS_DAYS};
pub use videos::{FoundVideo, MAX_VIDEOS_PER_TAB, MediaReport, Player, VideoAccess, VideoRequest};
