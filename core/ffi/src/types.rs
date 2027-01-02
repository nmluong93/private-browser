#![forbid(unsafe_code)]
//! Plain records and enums that cross the FFI boundary, with conversions to
//! and from the core's types. No logic lives here.

use pb_api as api;

use crate::load_errors::LoadErrorKind;
use crate::{HistoryRetentionKind, TabRetentionKind};

/// What the engine can do, reported once by the engine adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EngineCapabilitiesInfo {
    /// The engine can ask the core about every network request.
    pub per_request_blocking: bool,
    /// The engine can load precompiled blocking rules.
    pub declarative_rules: bool,
    /// The engine can use a custom DNS resolver.
    pub custom_dns: bool,
    /// The engine supports non-persistent (private) data stores.
    pub private_sessions: bool,
    /// The engine reports sound per tab and can mute a tab (ADR 0027).
    pub tab_audio: bool,
}

impl From<EngineCapabilitiesInfo> for api::EngineCapabilities {
    fn from(c: EngineCapabilitiesInfo) -> Self {
        Self {
            per_request_blocking: c.per_request_blocking,
            declarative_rules: c.declarative_rules,
            custom_dns: c.custom_dns,
            private_sessions: c.private_sessions,
            tab_audio: c.tab_audio,
        }
    }
}

/// Privacy settings the engine enforces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EnginePrivacyInfo {
    /// Block third-party cookies and partition storage.
    pub block_third_party_cookies: bool,
    /// Send `Sec-GPC: 1`.
    pub send_gpc: bool,
    /// Refuse plain-HTTP subresources and redirects.
    pub https_only: bool,
}

impl From<api::EnginePrivacy> for EnginePrivacyInfo {
    fn from(p: api::EnginePrivacy) -> Self {
        Self {
            block_third_party_cookies: p.block_third_party_cookies,
            send_gpc: p.send_gpc,
            https_only: p.https_only,
        }
    }
}

/// Rule formats a shields adapter accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RuleFormatKind {
    /// WebKit content-blocker JSON.
    WebKitContentRules,
    /// Rules for the built-in GeckoView extension.
    GeckoExtension,
    /// No precompiled rules: the engine asks per request.
    PerRequestMatcher,
}

impl From<RuleFormatKind> for api::RuleFormat {
    fn from(f: RuleFormatKind) -> Self {
        match f {
            RuleFormatKind::WebKitContentRules => Self::WebKitContentRules,
            RuleFormatKind::GeckoExtension => Self::GeckoExtension,
            RuleFormatKind::PerRequestMatcher => Self::PerRequestMatcher,
        }
    }
}

impl From<api::RuleFormat> for RuleFormatKind {
    fn from(f: api::RuleFormat) -> Self {
        match f {
            api::RuleFormat::WebKitContentRules => Self::WebKitContentRules,
            api::RuleFormat::GeckoExtension => Self::GeckoExtension,
            api::RuleFormat::PerRequestMatcher => Self::PerRequestMatcher,
        }
    }
}

/// How blocking reaches this engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BlockingKind {
    /// The shell asks a [`RequestMatcher`](crate::RequestMatcher) per request.
    PerRequest,
    /// The shell loads precompiled rules in this format.
    Declarative {
        /// Rule format.
        format: RuleFormatKind,
    },
}

impl From<api::BlockingStrategy> for BlockingKind {
    fn from(s: api::BlockingStrategy) -> Self {
        match s {
            api::BlockingStrategy::PerRequest => Self::PerRequest,
            api::BlockingStrategy::Declarative(f) => Self::Declarative { format: f.into() },
        }
    }
}

/// Search engines for address-bar searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SearchEngineKind {
    /// duckduckgo.com (default)
    DuckDuckGo,
    /// startpage.com
    Startpage,
    /// search.brave.com
    BraveSearch,
    /// mojeek.com
    Mojeek,
    /// google.com; may link searches to the user, so say so where it is
    /// offered (ADR 0035)
    Google,
}

impl From<SearchEngineKind> for api::SearchEngine {
    fn from(s: SearchEngineKind) -> Self {
        match s {
            SearchEngineKind::DuckDuckGo => Self::DuckDuckGo,
            SearchEngineKind::Startpage => Self::Startpage,
            SearchEngineKind::BraveSearch => Self::BraveSearch,
            SearchEngineKind::Mojeek => Self::Mojeek,
            SearchEngineKind::Google => Self::Google,
        }
    }
}

impl From<api::SearchEngine> for SearchEngineKind {
    fn from(s: api::SearchEngine) -> Self {
        match s {
            api::SearchEngine::DuckDuckGo => Self::DuckDuckGo,
            api::SearchEngine::Startpage => Self::Startpage,
            api::SearchEngine::BraveSearch => Self::BraveSearch,
            api::SearchEngine::Mojeek => Self::Mojeek,
            api::SearchEngine::Google => Self::Google,
        }
    }
}

/// The user's privacy settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PolicyInfo {
    /// Upgrade navigations to HTTPS.
    pub https_only: bool,
    /// Block third-party cookies.
    pub block_third_party_cookies: bool,
    /// Send Global Privacy Control.
    pub send_gpc: bool,
    /// Remove tracking parameters from URLs.
    pub strip_tracking_params: bool,
    /// Engine for address-bar searches.
    pub search_engine: SearchEngineKind,
    /// Use the cookie-banner filter lists.
    pub hide_cookie_banners: bool,
    /// Add per-site noise to fingerprintable values.
    pub block_fingerprinting: bool,
    /// Burn every time the app exits.
    pub clear_on_exit: bool,
    /// How long history keeps a page.
    pub history_retention: HistoryRetentionKind,
    /// Close normal tabs left unused this long.
    pub close_inactive_tabs: TabRetentionKind,
}

impl From<PolicyInfo> for api::PrivacyPolicy {
    fn from(p: PolicyInfo) -> Self {
        Self {
            https_only: p.https_only,
            block_third_party_cookies: p.block_third_party_cookies,
            send_gpc: p.send_gpc,
            strip_tracking_params: p.strip_tracking_params,
            search_engine: p.search_engine.into(),
            hide_cookie_banners: p.hide_cookie_banners,
            block_fingerprinting: p.block_fingerprinting,
            clear_on_exit: p.clear_on_exit,
            history_retention: p.history_retention.into(),
            close_inactive_tabs: p.close_inactive_tabs.into(),
        }
    }
}

impl From<api::PrivacyPolicy> for PolicyInfo {
    fn from(p: api::PrivacyPolicy) -> Self {
        Self {
            https_only: p.https_only,
            block_third_party_cookies: p.block_third_party_cookies,
            send_gpc: p.send_gpc,
            strip_tracking_params: p.strip_tracking_params,
            search_engine: p.search_engine.into(),
            hide_cookie_banners: p.hide_cookie_banners,
            block_fingerprinting: p.block_fingerprinting,
            clear_on_exit: p.clear_on_exit,
            history_retention: p.history_retention.into(),
            close_inactive_tabs: p.close_inactive_tabs.into(),
        }
    }
}

/// The most private settings, which the browser ships with.
#[uniffi::export]
pub fn default_policy() -> PolicyInfo {
    api::PrivacyPolicy::default().into()
}

/// One tab as the UI renders it.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct TabInfo {
    /// Stable id.
    pub id: u64,
    /// Current page URL.
    pub url: Option<String>,
    /// Page title, already sanitized.
    pub title: Option<String>,
    /// Private tab.
    pub private: bool,
    /// Pinned: shown first, kept by "close other tabs".
    pub pinned: bool,
    /// A load is in progress.
    pub loading: bool,
    /// Load progress, 0 to 100.
    pub progress: u8,
    /// Back is possible.
    pub can_go_back: bool,
    /// Forward is possible.
    pub can_go_forward: bool,
    /// Requests blocked on the current page.
    pub blocked_count: u32,
    /// The tab is a placeholder without an engine view.
    pub discarded: bool,
    /// Why the last load failed; show `BrowserCore::error_page`.
    pub load_error: Option<LoadErrorKind>,
    /// The page search in progress: show the find bar.
    pub find: Option<FindInfo>,
    /// The page is playing sound: show a speaker on the tab.
    pub playing_audio: bool,
    /// The user muted the tab: show a crossed-out speaker.
    pub muted: bool,
    /// The tab asks for desktop pages: check "Request desktop site".
    pub desktop_mode: bool,
}

/// A find-in-page search and its matches.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindInfo {
    /// What the user is looking for.
    pub query: String,
    /// The highlighted match, from 1; `0` when there is none (yet).
    pub current: u32,
    /// Matches on the page.
    pub total: u32,
}

impl std::fmt::Debug for FindInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FindInfo({}/{})", self.current, self.total)
    }
}

impl From<&api::FindInPage> for FindInfo {
    fn from(f: &api::FindInPage) -> Self {
        Self {
            query: f.query.clone(),
            current: f.current,
            total: f.total,
        }
    }
}

impl From<&api::Tab> for TabInfo {
    fn from(t: &api::Tab) -> Self {
        Self {
            id: t.id.0,
            url: t.url.clone(),
            title: t.title.clone(),
            private: t.private,
            pinned: t.pinned,
            loading: t.loading,
            progress: t.progress,
            can_go_back: t.can_go_back,
            can_go_forward: t.can_go_forward,
            blocked_count: t.blocked_count,
            discarded: t.discarded,
            load_error: t.load_error.map(LoadErrorKind::from),
            find: t.find.as_ref().map(FindInfo::from),
            playing_audio: t.playing_audio,
            muted: t.muted,
            desktop_mode: t.desktop_mode,
        }
    }
}

/// Everything the UI renders.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BrowserSnapshot {
    /// Tabs in display order.
    pub tabs: Vec<TabInfo>,
    /// Focused tab.
    pub active: Option<u64>,
    /// "Reopen closed tab" is available.
    pub can_reopen_closed_tab: bool,
}

impl From<&api::BrowserState> for BrowserSnapshot {
    fn from(s: &api::BrowserState) -> Self {
        Self {
            tabs: s.tabs().iter().map(|t| TabInfo::from(t.as_ref())).collect(),
            active: s.active().map(|t| t.0),
            can_reopen_closed_tab: s.can_reopen_closed_tab(),
        }
    }
}

// URLs and titles are user data: print counts and ids only.
impl std::fmt::Debug for TabInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TabInfo({})", self.id)
    }
}

impl std::fmt::Debug for BrowserSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BrowserSnapshot({} tabs)", self.tabs.len())
    }
}

/// Something that happened in the engine, reported by the shell.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EngineEventInfo {
    /// A load started.
    LoadStarted {
        /// Tab.
        tab: u64,
    },
    /// Load progress.
    Progress {
        /// Tab.
        tab: u64,
        /// Percent, clamped to 100.
        percent: u8,
    },
    /// The load finished (or was stopped).
    LoadFinished {
        /// Tab.
        tab: u64,
    },
    /// The main page failed to load.
    LoadFailed {
        /// Tab.
        tab: u64,
        /// Why, as a code; never the engine's message.
        error: LoadErrorKind,
    },
    /// The tab shows the page at this URL now.
    UrlChanged {
        /// Tab.
        tab: u64,
        /// New URL, untrusted.
        url: String,
    },
    /// A load that shows no page yet is for this address: send it when the
    /// page itself starts a load, and right before `LoadFailed`.
    LoadingUrl {
        /// Tab.
        tab: u64,
        /// The load's URL, untrusted.
        url: String,
    },
    /// The title changed.
    TitleChanged {
        /// Tab.
        tab: u64,
        /// New title, untrusted.
        title: String,
    },
    /// Back/forward availability changed.
    HistoryChanged {
        /// Tab.
        tab: u64,
        /// Back is possible.
        can_go_back: bool,
        /// Forward is possible.
        can_go_forward: bool,
    },
    /// Requests were blocked.
    RequestsBlocked {
        /// Tab.
        tab: u64,
        /// How many since the last report.
        count: u32,
    },
    /// The tab started or stopped playing sound.
    AudioChanged {
        /// Tab.
        tab: u64,
        /// Sound is playing (muted or not).
        playing: bool,
    },
    /// The matches for the tab's search, after a find step.
    FindResult {
        /// Tab.
        tab: u64,
        /// The highlighted match, from 1; `0` for none.
        current: u32,
        /// Matches on the page.
        total: u32,
    },
}

impl From<EngineEventInfo> for api::EngineEvent {
    fn from(e: EngineEventInfo) -> Self {
        use api::TabId as T;
        match e {
            EngineEventInfo::LoadStarted { tab } => Self::LoadStarted(T(tab)),
            EngineEventInfo::Progress { tab, percent } => Self::Progress {
                tab: T(tab),
                percent,
            },
            EngineEventInfo::LoadFinished { tab } => Self::LoadFinished(T(tab)),
            EngineEventInfo::LoadFailed { tab, error } => Self::LoadFailed {
                tab: T(tab),
                error: error.into(),
            },
            EngineEventInfo::UrlChanged { tab, url } => Self::UrlChanged { tab: T(tab), url },
            EngineEventInfo::LoadingUrl { tab, url } => Self::LoadingUrl { tab: T(tab), url },
            EngineEventInfo::TitleChanged { tab, title } => {
                Self::TitleChanged { tab: T(tab), title }
            }
            EngineEventInfo::HistoryChanged {
                tab,
                can_go_back,
                can_go_forward,
            } => Self::HistoryChanged {
                tab: T(tab),
                can_go_back,
                can_go_forward,
            },
            EngineEventInfo::RequestsBlocked { tab, count } => {
                Self::RequestsBlocked { tab: T(tab), count }
            }
            EngineEventInfo::AudioChanged { tab, playing } => Self::AudioChanged {
                tab: T(tab),
                playing,
            },
            EngineEventInfo::FindResult {
                tab,
                current,
                total,
            } => Self::FindResult {
                tab: T(tab),
                current,
                total,
            },
        }
    }
}

/// What the shields badge shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ShieldsStatusInfo {
    /// Shields on for this site.
    pub enabled: bool,
    /// Requests blocked on this page.
    pub blocked: u32,
    /// The user can toggle shields here.
    pub can_toggle: bool,
}

impl From<api::ShieldsStatus> for ShieldsStatusInfo {
    fn from(s: api::ShieldsStatus) -> Self {
        Self {
            enabled: s.enabled,
            blocked: s.blocked,
            can_toggle: s.can_toggle,
        }
    }
}

/// What the address bar will do with the typed text.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AddressKind {
    /// Load this web address.
    Url {
        /// Prepared URL.
        url: String,
    },
    /// Search; load this results page.
    Search {
        /// Results URL.
        url: String,
    },
}

impl From<api::AddressInput> for AddressKind {
    fn from(a: api::AddressInput) -> Self {
        match a {
            api::AddressInput::Url(url) => Self::Url { url },
            api::AddressInput::Search(url) => Self::Search { url },
        }
    }
}

/// Kind of a network request, for per-request blocking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ResourceKind {
    /// Top-level page.
    Document,
    /// Frame.
    Subdocument,
    /// Script.
    Script,
    /// Stylesheet.
    Stylesheet,
    /// Image.
    Image,
    /// Font.
    Font,
    /// Audio or video.
    Media,
    /// fetch / XMLHttpRequest.
    Xhr,
    /// WebSocket.
    WebSocket,
    /// Beacon or ping.
    Ping,
    /// A new tab or window a page opens; ask before opening it.
    Popup,
    /// Anything else.
    Other,
}

impl From<ResourceKind> for api::ResourceType {
    fn from(r: ResourceKind) -> Self {
        match r {
            ResourceKind::Document => Self::Document,
            ResourceKind::Subdocument => Self::Subdocument,
            ResourceKind::Script => Self::Script,
            ResourceKind::Stylesheet => Self::Stylesheet,
            ResourceKind::Image => Self::Image,
            ResourceKind::Font => Self::Font,
            ResourceKind::Media => Self::Media,
            ResourceKind::Xhr => Self::Xhr,
            ResourceKind::WebSocket => Self::WebSocket,
            ResourceKind::Ping => Self::Ping,
            ResourceKind::Popup => Self::Popup,
            ResourceKind::Other => Self::Other,
        }
    }
}

impl std::fmt::Debug for AddressKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Url { .. } => "Url",
            Self::Search { .. } => "Search",
        })
    }
}

impl std::fmt::Debug for EngineEventInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", api::EngineEvent::from(self.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BrowserCommand;

    #[test]
    fn debug_output_hides_urls_and_titles() {
        let shown = format!(
            "{:?} {:?} {:?}",
            AddressKind::Url {
                url: "https://secret.example/".into()
            },
            BrowserCommand::Navigate {
                tab: 1,
                url: "https://secret.example/".into()
            },
            EngineEventInfo::TitleChanged {
                tab: 1,
                title: "secret".into()
            }
        );
        assert!(!shown.contains("secret"), "{shown}");
    }
}
