use crate::{EngineCapabilities, PortError};

/// Identifier of a tab, allocated by the core and passed to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// Privacy settings the engine itself must enforce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePrivacy {
    /// Block third-party cookies and partition storage per top-level site.
    pub block_third_party_cookies: bool,
    /// Send the `Sec-GPC: 1` Global Privacy Control header on every request.
    pub send_gpc: bool,
    /// Refuse plain-HTTP subresources and redirects (HTTPS-only mode).
    pub https_only: bool,
}

/// Why a page load failed: a code only, never the URL or the engine's own
/// message (which can contain the host). Adapters map their engine's
/// errors to the closest code and use [`LoadError::Other`] for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadError {
    /// The device has no network connection.
    Offline,
    /// The host name does not resolve.
    HostNotFound,
    /// The server refused or dropped the connection.
    ConnectionFailed,
    /// The server did not answer in time.
    TimedOut,
    /// The secure connection failed (bad or untrusted certificate, failed
    /// TLS handshake). The browser never offers to ignore this. When the
    /// core upgraded the page from `http`, it reports the failure as
    /// [`LoadError::HttpsUnavailable`] instead: the user may then choose
    /// plain HTTP for the site, but never the broken HTTPS (ADR 0013).
    InsecureConnection,
    /// The site has no working HTTPS. Engines that know it (an HTTPS-only
    /// mode) may report it directly; otherwise the core concludes it when
    /// a page it upgraded from `http` fails to connect securely (ADR 0013).
    HttpsUnavailable,
    /// The site is on the app's list of phishing and malware sites, so the
    /// adapter refused to load it. Adapters ask `pb_api::SiteGuard` before
    /// every main-page load, redirects included (ADR 0032). The page
    /// before it stays on screen; `stop` then ends the warning, and the
    /// adapter reports that page's URL again.
    DangerousSite,
    /// Any other failure.
    Other,
}

/// Something that happened inside the engine, reported by the shell to the
/// core (`Core::handle_engine_event`).
///
/// Events come from web content and are untrusted: the core validates and
/// bounds every field before it reaches state.
#[derive(Clone, PartialEq, Eq)]
pub enum EngineEvent {
    /// A page load started in the tab.
    LoadStarted(TabId),
    /// Load progress, 0 to 100.
    Progress {
        /// Tab.
        tab: TabId,
        /// Percent loaded; values over 100 are clamped.
        percent: u8,
    },
    /// The page finished loading. A failed load reports
    /// [`EngineEvent::LoadFailed`] instead; a stopped load reports this.
    LoadFinished(TabId),
    /// The main page failed to load; the tab stops loading.
    LoadFailed {
        /// Tab.
        tab: TabId,
        /// Why, as a code.
        error: LoadError,
    },
    /// The tab shows the page at this URL now (new page, history
    /// navigation, in-page link). Never sent for a load that shows no page
    /// yet: the address bar and permissions trust it.
    UrlChanged {
        /// Tab.
        tab: TabId,
        /// New URL, as reported by the engine.
        url: String,
    },
    /// A load that shows no page yet is for this address: sent when the
    /// page itself starts a load (a link, a script) and right before
    /// [`EngineEvent::LoadFailed`] with the address that failed. The tab
    /// goes on showing the address of the page on screen.
    LoadingUrl {
        /// Tab.
        tab: TabId,
        /// The load's URL, as reported by the engine.
        url: String,
    },
    /// The page title changed.
    TitleChanged {
        /// Tab.
        tab: TabId,
        /// New title, as reported by the page.
        title: String,
    },
    /// The tab's back/forward history changed.
    HistoryChanged {
        /// Tab.
        tab: TabId,
        /// A back navigation is possible.
        can_go_back: bool,
        /// A forward navigation is possible.
        can_go_forward: bool,
    },
    /// The engine blocked `count` requests in the tab (declarative engines
    /// that can report it, or the shell's per-request path).
    RequestsBlocked {
        /// Tab.
        tab: TabId,
        /// Number of requests blocked since the last report.
        count: u32,
    },
    /// Find-in-page matches after a [`FindRequest`] (ADR 0025).
    FindResult {
        /// Tab.
        tab: TabId,
        /// The highlighted match, from 1; `0` when there is none.
        current: u32,
        /// Matches on the page (an engine that cannot count reports `1`
        /// when the match it found is the only one it knows of).
        total: u32,
    },
    /// The tab started or stopped playing sound (ADR 0027).
    AudioChanged {
        /// Tab.
        tab: TabId,
        /// Sound is playing (muted or not).
        playing: bool,
    },
}

/// A find-in-page step for [`EnginePort::find`] (ADR 0025).
#[derive(Clone, PartialEq, Eq)]
pub enum FindRequest {
    /// Find `query` (case-insensitive) and highlight the first match.
    Start(String),
    /// Highlight the next match, wrapping at the end.
    Next,
    /// Highlight the previous match, wrapping at the start.
    Previous,
    /// Remove the highlights.
    Stop,
}

// The query is what the user typed: never print it.
impl std::fmt::Debug for FindRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Start(_) => "Start",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Stop => "Stop",
        })
    }
}

// URLs and titles are user data: never print them.
impl std::fmt::Debug for EngineEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoadStarted(t) => write!(f, "LoadStarted({})", t.0),
            Self::Progress { tab, percent } => write!(f, "Progress({}, {percent})", tab.0),
            Self::LoadFinished(t) => write!(f, "LoadFinished({})", t.0),
            Self::LoadFailed { tab, error } => write!(f, "LoadFailed({}, {error:?})", tab.0),
            Self::UrlChanged { tab, .. } => write!(f, "UrlChanged({})", tab.0),
            Self::LoadingUrl { tab, .. } => write!(f, "LoadingUrl({})", tab.0),
            Self::TitleChanged { tab, .. } => write!(f, "TitleChanged({})", tab.0),
            Self::HistoryChanged {
                tab,
                can_go_back,
                can_go_forward,
            } => write!(
                f,
                "HistoryChanged({}, {can_go_back}, {can_go_forward})",
                tab.0
            ),
            Self::RequestsBlocked { tab, count } => {
                write!(f, "RequestsBlocked({}, {count})", tab.0)
            }
            Self::FindResult {
                tab,
                current,
                total,
            } => write!(f, "FindResult({}, {current}/{total})", tab.0),
            Self::AudioChanged { tab, playing } => {
                write!(f, "AudioChanged({}, {playing})", tab.0)
            }
        }
    }
}

impl EngineEvent {
    /// The tab the event is about.
    pub fn tab(&self) -> TabId {
        match self {
            Self::LoadStarted(t) | Self::LoadFinished(t) => *t,
            Self::Progress { tab, .. }
            | Self::LoadFailed { tab, .. }
            | Self::UrlChanged { tab, .. }
            | Self::LoadingUrl { tab, .. }
            | Self::TitleChanged { tab, .. }
            | Self::HistoryChanged { tab, .. }
            | Self::RequestsBlocked { tab, .. }
            | Self::FindResult { tab, .. }
            | Self::AudioChanged { tab, .. } => *tab,
        }
    }
}

/// The web engine adapter implemented by each shell (WKWebView, GeckoView, ...).
///
/// # Contract
/// - [`capabilities`](Self::capabilities) is constant for the adapter's lifetime.
/// - `open_tab` with an id that is already open returns `Ok(())` and changes nothing.
/// - Every per-tab method on an unknown id returns [`PortError::UnknownTab`].
/// - `open_tab(.., private = true)` must use a non-persistent data store; if the
///   engine cannot, `capabilities().private_sessions` must be `false` and the
///   call returns [`PortError::Unsupported`].
/// - `go_back` / `go_forward` with nothing to go to, and `stop` with nothing
///   loading, return `Ok(())` and change nothing.
/// - `apply_privacy` applies to all tabs, open and future, and replaces the
///   previous settings.
/// - `clear_website_data` deletes cookies, caches and site storage of the
///   persistent data store, for all sites; open tabs stay open. It returns
///   `Ok(())` when there is nothing to delete.
/// - `clear_site_data(site)` deletes cookies, caches and site storage that
///   `site` (a lowercase host name, as `pb_privacy::site_host` gives it) or
///   its subdomains stored in the persistent store; other sites' data and
///   private sessions are untouched. An engine that cannot clear a single
///   host must clear the whole registrable domain that contains `site`
///   (more is never less private), never less. It returns `Ok(())` when
///   there is nothing to delete.
/// - URLs passed in have already been cleaned by the core; adapters must not log them.
/// - `load_url` loads the main page exactly as given, plain `http` included:
///   the core upgrades to HTTPS itself and only passes `http` once the user
///   chose it for that site (ADR 0013).
/// - A main-page load that fails is reported as [`EngineEvent::LoadFailed`]
///   with a [`LoadError`] code, never with the engine's message. Report the
///   address that failed (after redirects) with `LoadingUrl` right before
///   `LoadFailed`. After it, send
///   `UrlChanged` only when the engine really shows a different page (it
///   clears the error page), not when it reverts its URL to the previous
///   page after a failed provisional load, and never for its own error
///   pages.
/// - A load that the page starts itself, over an address the core did not
///   ask for, is reported with [`EngineEvent::LoadingUrl`] before
///   `LoadStarted`, so the old page never stands under the new address.
/// - `find` searches the tab's current page, case-insensitive, and
///   reports [`EngineEvent::FindResult`] after each `Start`, `Next` and
///   `Previous`. `Next`, `Previous` and `Stop` with no search active
///   return `Ok(())` and change nothing. A new page load ends the search.
///   Adapters must not log the query.
/// - `set_zoom` sets the page zoom of the tab's view, in percent (50 to
///   300). It applies to the current page and stays for later pages in
///   that view until set again; a new view starts at 100. WebKit:
///   `WKWebView.pageZoom`; GeckoView: the session's page zoom where the
///   engine has one. An engine that cannot zoom pages returns
///   `Unsupported`.
/// - With the `tab_audio` capability, `set_muted` silences or unsilences
///   the tab's view (it stays for later pages in that view; a new view
///   starts unmuted), and adapters report sound starting and stopping
///   with [`EngineEvent::AudioChanged`] (GeckoView: the `MediaSession`
///   delegate and `MediaSession.muteAudio`). Without it (WebKit has no
///   public per-view mute or audibility API), `set_muted` returns
///   `Unsupported` and no `AudioChanged` is sent.
/// - `set_desktop_mode` makes the tab's view ask for desktop pages
///   (desktop user agent and viewport) or the platform's default, for
///   loads from then on; the core reloads the page after. A new view
///   starts in the default mode. WebKit: `WKWebpagePreferences.
///   preferredContentMode`; GeckoView: `GeckoSessionSettings` user-agent
///   and viewport modes.
/// - Adapters report what happens in the engine back through
///   `Core::handle_engine_event` ([`EngineEvent`]).
pub trait EnginePort: Send + Sync {
    /// Features this engine supports.
    fn capabilities(&self) -> EngineCapabilities;
    /// Create a tab with the given id.
    fn open_tab(&self, id: TabId, private: bool) -> Result<(), PortError>;
    /// Destroy a tab and release its resources.
    fn close_tab(&self, id: TabId) -> Result<(), PortError>;
    /// Navigate a tab to `url`.
    fn load_url(&self, id: TabId, url: &str) -> Result<(), PortError>;
    /// Go one step back in the tab's history.
    fn go_back(&self, id: TabId) -> Result<(), PortError>;
    /// Go one step forward in the tab's history.
    fn go_forward(&self, id: TabId) -> Result<(), PortError>;
    /// Reload the current page.
    fn reload(&self, id: TabId) -> Result<(), PortError>;
    /// Stop loading the current page.
    fn stop(&self, id: TabId) -> Result<(), PortError>;
    /// Enforce these privacy settings in the engine.
    fn apply_privacy(&self, settings: EnginePrivacy) -> Result<(), PortError>;
    /// Delete all website data of the persistent store ("Burn").
    fn clear_website_data(&self) -> Result<(), PortError>;
    /// Delete one site's website data ("Forget this site").
    fn clear_site_data(&self, site: &str) -> Result<(), PortError>;
    /// Find text in the tab's page (ADR 0025).
    fn find(&self, id: TabId, request: &FindRequest) -> Result<(), PortError>;
    /// Set the tab's page zoom in percent (ADR 0026).
    fn set_zoom(&self, id: TabId, percent: u16) -> Result<(), PortError>;
    /// Mute or unmute the tab (ADR 0027).
    fn set_muted(&self, id: TabId, muted: bool) -> Result<(), PortError>;
    /// Ask for desktop or default pages in the tab (ADR 0028).
    fn set_desktop_mode(&self, id: TabId, desktop: bool) -> Result<(), PortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_dangerous_site_is_reported_without_its_address() {
        let e = EngineEvent::LoadFailed {
            tab: TabId(3),
            error: LoadError::DangerousSite,
        };
        assert_eq!(e.tab(), TabId(3));
        assert!(format!("{e:?}").contains("DangerousSite"));
    }

    #[test]
    fn event_debug_output_hides_urls_and_titles() {
        let e = EngineEvent::UrlChanged {
            tab: TabId(3),
            url: "https://secret.example/?q=private".into(),
        };
        let t = EngineEvent::TitleChanged {
            tab: TabId(3),
            title: "My bank statement".into(),
        };
        for shown in [format!("{e:?}"), format!("{t:?}")] {
            assert!(
                !shown.contains("secret") && !shown.contains("bank"),
                "{shown}"
            );
            assert!(shown.contains('3'), "{shown}");
        }
    }

    #[test]
    fn load_errors_stay_one_byte() {
        // Every tab carries one; keep it a plain code.
        assert_eq!(std::mem::size_of::<Option<LoadError>>(), 1);
    }

    #[test]
    fn a_failed_load_prints_only_its_code() {
        let e = EngineEvent::LoadFailed {
            tab: TabId(4),
            error: LoadError::HostNotFound,
        };
        assert_eq!(format!("{e:?}"), "LoadFailed(4, HostNotFound)");
    }

    #[test]
    fn every_event_names_its_tab() {
        let tab = TabId(9);
        let events = [
            EngineEvent::LoadStarted(tab),
            EngineEvent::Progress { tab, percent: 5 },
            EngineEvent::LoadFinished(tab),
            EngineEvent::LoadFailed {
                tab,
                error: LoadError::Offline,
            },
            EngineEvent::UrlChanged {
                tab,
                url: String::new(),
            },
            EngineEvent::LoadingUrl {
                tab,
                url: String::new(),
            },
            EngineEvent::TitleChanged {
                tab,
                title: String::new(),
            },
            EngineEvent::HistoryChanged {
                tab,
                can_go_back: true,
                can_go_forward: false,
            },
            EngineEvent::RequestsBlocked { tab, count: 1 },
        ];
        assert!(events.iter().all(|e| e.tab() == tab));
    }

    #[test]
    fn the_address_of_a_load_is_never_printed() {
        let e = EngineEvent::LoadingUrl {
            tab: TabId(4),
            url: "https://secret.example/".into(),
        };
        assert_eq!(format!("{e:?}"), "LoadingUrl(4)");
    }
}
