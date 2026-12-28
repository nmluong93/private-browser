#![forbid(unsafe_code)]
//! Plain records and enums that cross the FFI boundary, with conversions to
//! and from the core's types. No logic lives here.

use pb_api as api;

use crate::HistoryRetentionKind;
use crate::load_errors::LoadErrorKind;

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
}

impl From<EngineCapabilitiesInfo> for api::EngineCapabilities {
    fn from(c: EngineCapabilitiesInfo) -> Self {
        Self {
            per_request_blocking: c.per_request_blocking,
            declarative_rules: c.declarative_rules,
            custom_dns: c.custom_dns,
            private_sessions: c.private_sessions,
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
}

impl From<SearchEngineKind> for api::SearchEngine {
    fn from(s: SearchEngineKind) -> Self {
        match s {
            SearchEngineKind::DuckDuckGo => Self::DuckDuckGo,
            SearchEngineKind::Startpage => Self::Startpage,
            SearchEngineKind::BraveSearch => Self::BraveSearch,
            SearchEngineKind::Mojeek => Self::Mojeek,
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
}

impl From<&api::Tab> for TabInfo {
    fn from(t: &api::Tab) -> Self {
        Self {
            id: t.id.0,
            url: t.url.clone(),
            title: t.title.clone(),
            private: t.private,
            loading: t.loading,
            progress: t.progress,
            can_go_back: t.can_go_back,
            can_go_forward: t.can_go_forward,
            blocked_count: t.blocked_count,
            discarded: t.discarded,
            load_error: t.load_error.map(LoadErrorKind::from),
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

/// A user action.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum BrowserCommand {
    /// Open a tab, optionally loading a URL.
    OpenTab {
        /// URL to load.
        url: Option<String>,
        /// Private tab.
        private: bool,
    },
    /// Close a tab.
    CloseTab {
        /// Tab.
        tab: u64,
    },
    /// Focus a tab.
    ActivateTab {
        /// Tab.
        tab: u64,
    },
    /// Load a URL in a tab.
    Navigate {
        /// Tab.
        tab: u64,
        /// URL.
        url: String,
    },
    /// Back.
    GoBack {
        /// Tab.
        tab: u64,
    },
    /// Forward.
    GoForward {
        /// Tab.
        tab: u64,
    },
    /// Reload.
    Reload {
        /// Tab.
        tab: u64,
    },
    /// Stop loading.
    Stop {
        /// Tab.
        tab: u64,
    },
    /// Reopen the last closed tab.
    ReopenClosedTab,
    /// Close every private tab.
    CloseAllPrivateTabs,
    /// Erase everything: website data, every tab, closed tabs. The shell
    /// then clears history (`BrowserData::clear_history`), deletes the
    /// saved session, and saves `export_settings` again (remembered site
    /// permissions are forgotten).
    Burn,
    /// Drop a background tab's view to save memory.
    DiscardTab {
        /// Tab.
        tab: u64,
    },
}

impl From<BrowserCommand> for api::Command {
    fn from(c: BrowserCommand) -> Self {
        use api::TabId as T;
        match c {
            BrowserCommand::OpenTab { url, private } => Self::OpenTab { url, private },
            BrowserCommand::CloseTab { tab } => Self::CloseTab(T(tab)),
            BrowserCommand::ActivateTab { tab } => Self::ActivateTab(T(tab)),
            BrowserCommand::Navigate { tab, url } => Self::Navigate { tab: T(tab), url },
            BrowserCommand::GoBack { tab } => Self::GoBack(T(tab)),
            BrowserCommand::GoForward { tab } => Self::GoForward(T(tab)),
            BrowserCommand::Reload { tab } => Self::Reload(T(tab)),
            BrowserCommand::Stop { tab } => Self::Stop(T(tab)),
            BrowserCommand::ReopenClosedTab => Self::ReopenClosedTab,
            BrowserCommand::CloseAllPrivateTabs => Self::CloseAllPrivateTabs,
            BrowserCommand::Burn => Self::Burn,
            BrowserCommand::DiscardTab { tab } => Self::DiscardTab(T(tab)),
        }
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
    /// The URL changed.
    UrlChanged {
        /// Tab.
        tab: u64,
        /// New URL, untrusted.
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

impl std::fmt::Debug for BrowserCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", api::Command::from(self.clone()))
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
