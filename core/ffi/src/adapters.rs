#![forbid(unsafe_code)]
//! Port traits implemented in Swift or Kotlin, and the bridges that make
//! them the core's [`EnginePort`] and [`ShieldsTarget`].
//!
//! The contracts are the ports' contracts (see `pb-ports`); shells check
//! their adapters against the conformance suite.

use std::sync::Arc;

use pb_api::{
    EngineCapabilities, EnginePort, EnginePrivacy, PortError, RuleFormat, RulePayload,
    ShieldsTarget, TabId,
};

use crate::{
    AdapterError, EngineCapabilitiesInfo, EnginePrivacyInfo, FindRequestInfo, RuleFormatKind,
};

/// The web engine (WKWebView, GeckoView, ...), implemented by the shell.
/// Same contract as the core's `EnginePort`. Report what happens in the
/// engine with `BrowserCore::handle_engine_event`, which is safe to call
/// from inside these methods. Do not call other `BrowserCore` methods from
/// inside them: the core is busy with the call that reached the adapter.
#[uniffi::export(with_foreign)]
pub trait EngineAdapter: Send + Sync {
    /// Constant capabilities.
    fn capabilities(&self) -> EngineCapabilitiesInfo;
    /// Create a tab view; private tabs use a non-persistent data store.
    fn open_tab(&self, id: u64, private: bool) -> Result<(), AdapterError>;
    /// Destroy a tab view.
    fn close_tab(&self, id: u64) -> Result<(), AdapterError>;
    /// Load an already-cleaned URL. Do not log it.
    fn load_url(&self, id: u64, url: String) -> Result<(), AdapterError>;
    /// Go back; a no-op when not possible.
    fn go_back(&self, id: u64) -> Result<(), AdapterError>;
    /// Go forward; a no-op when not possible.
    fn go_forward(&self, id: u64) -> Result<(), AdapterError>;
    /// Reload.
    fn reload(&self, id: u64) -> Result<(), AdapterError>;
    /// Stop loading; a no-op when idle.
    fn stop(&self, id: u64) -> Result<(), AdapterError>;
    /// Apply privacy settings to all tabs, replacing earlier ones.
    fn apply_privacy(&self, settings: EnginePrivacyInfo) -> Result<(), AdapterError>;
    /// Delete cookies, caches and site storage of the persistent store.
    fn clear_website_data(&self) -> Result<(), AdapterError>;
    /// Delete one site's (and its subdomains') cookies, caches and site
    /// storage in the persistent store; if the engine cannot clear a
    /// single host, clear the registrable domain containing `site`.
    /// WebKit: `WKWebsiteDataStore` records whose `displayName` (a
    /// registrable domain) equals `site` or of which `site` is a subdomain
    /// (`site` ends with `"." + displayName`). GeckoView:
    /// `StorageController.clearDataFromBaseDomain` with the base domain of
    /// `site`.
    fn clear_site_data(&self, site: String) -> Result<(), AdapterError>;
    /// A find-in-page step (ADR 0025). Report the matches with
    /// `EngineEventInfo::FindResult`. WebKit: `WKWebView.find(_:configuration:)`
    /// (or the find interaction); GeckoView: `SessionFinder.find`/`clear`.
    /// Next, previous and stop are no-ops when no search is active. Do not
    /// log the query.
    fn find(&self, id: u64, request: FindRequestInfo) -> Result<(), AdapterError>;
    /// Set the tab's page zoom in percent, 50 to 300 (ADR 0026). It stays
    /// for later pages in the view until set again; a new view starts at
    /// 100. WebKit: `WKWebView.pageZoom`. An engine that cannot zoom pages
    /// returns `AdapterError::Unsupported`.
    fn set_zoom(&self, id: u64, percent: u16) -> Result<(), AdapterError>;
    /// Mute or unmute the tab (ADR 0027), when the capabilities report
    /// `tab_audio`. It stays for later pages in the view; a new view
    /// starts unmuted. Report sound starting and stopping with
    /// `EngineEventInfo::AudioChanged`. GeckoView: `MediaSession.muteAudio`
    /// and the media session delegate. Without `tab_audio` (WebKit has no
    /// public per-view mute API), return `AdapterError::Unsupported`.
    fn set_muted(&self, id: u64, muted: bool) -> Result<(), AdapterError>;
    /// Ask for desktop pages (desktop user agent and viewport) or the
    /// platform default, for loads from then on (ADR 0028); the core
    /// reloads after. A new view starts in the default mode. WebKit:
    /// `WKWebpagePreferences.preferredContentMode`; GeckoView:
    /// `GeckoSessionSettings` user-agent and viewport modes.
    fn set_desktop_mode(&self, id: u64, desktop: bool) -> Result<(), AdapterError>;
}

/// Where compiled blocking rules go, implemented by the shell. Same
/// contract as the core's `ShieldsTarget`; `apply` may compile in the
/// background but must keep the old rules until the new ones work.
#[uniffi::export(with_foreign)]
pub trait ShieldsAdapter: Send + Sync {
    /// Accepted formats, most preferred first.
    fn accepted_formats(&self) -> Vec<RuleFormatKind>;
    /// Replace the active rules.
    fn apply(&self, format: RuleFormatKind, rules: Vec<u8>) -> Result<(), AdapterError>;
}

/// [`EnginePort`] backed by a foreign [`EngineAdapter`].
pub(crate) struct EngineBridge(pub(crate) Arc<dyn EngineAdapter>);

impl EnginePort for EngineBridge {
    fn capabilities(&self) -> EngineCapabilities {
        self.0.capabilities().into()
    }

    fn open_tab(&self, id: TabId, private: bool) -> Result<(), PortError> {
        Ok(self.0.open_tab(id.0, private)?)
    }

    fn close_tab(&self, id: TabId) -> Result<(), PortError> {
        Ok(self.0.close_tab(id.0)?)
    }

    fn load_url(&self, id: TabId, url: &str) -> Result<(), PortError> {
        Ok(self.0.load_url(id.0, url.to_owned())?)
    }

    fn go_back(&self, id: TabId) -> Result<(), PortError> {
        Ok(self.0.go_back(id.0)?)
    }

    fn go_forward(&self, id: TabId) -> Result<(), PortError> {
        Ok(self.0.go_forward(id.0)?)
    }

    fn reload(&self, id: TabId) -> Result<(), PortError> {
        Ok(self.0.reload(id.0)?)
    }

    fn stop(&self, id: TabId) -> Result<(), PortError> {
        Ok(self.0.stop(id.0)?)
    }

    fn apply_privacy(&self, settings: EnginePrivacy) -> Result<(), PortError> {
        Ok(self.0.apply_privacy(settings.into())?)
    }

    fn clear_website_data(&self) -> Result<(), PortError> {
        Ok(self.0.clear_website_data()?)
    }

    fn clear_site_data(&self, site: &str) -> Result<(), PortError> {
        Ok(self.0.clear_site_data(site.to_owned())?)
    }
    fn find(&self, id: TabId, request: &pb_api::FindRequest) -> Result<(), PortError> {
        Ok(self.0.find(id.0, request.into())?)
    }
    fn set_zoom(&self, id: TabId, percent: u16) -> Result<(), PortError> {
        Ok(self.0.set_zoom(id.0, percent)?)
    }
    fn set_muted(&self, id: TabId, muted: bool) -> Result<(), PortError> {
        Ok(self.0.set_muted(id.0, muted)?)
    }
    fn set_desktop_mode(&self, id: TabId, desktop: bool) -> Result<(), PortError> {
        Ok(self.0.set_desktop_mode(id.0, desktop)?)
    }
}

/// [`ShieldsTarget`] backed by a foreign [`ShieldsAdapter`].
pub(crate) struct ShieldsBridge(pub(crate) Arc<dyn ShieldsAdapter>);

impl ShieldsTarget for ShieldsBridge {
    fn accepted_formats(&self) -> Vec<RuleFormat> {
        self.0
            .accepted_formats()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    fn apply(&self, payload: &RulePayload) -> Result<(), PortError> {
        // The foreign side takes ownership, so the rules are copied once per
        // rule update (rare: list updates and site-shields changes).
        Ok(self.0.apply(payload.format.into(), payload.bytes.clone())?)
    }
}

#[cfg(test)]
mod tests {
    use pb_ports::conformance;
    use pb_ports::fakes::FakeEngine;

    use super::*;

    /// The shared fake, seen from Swift or Kotlin.
    struct Foreign(FakeEngine);

    fn err(e: PortError) -> AdapterError {
        match e {
            PortError::UnknownTab(id) => AdapterError::UnknownTab { id },
            PortError::Unsupported => AdapterError::Unsupported,
            PortError::Platform(reason) => AdapterError::Platform { reason },
        }
    }

    impl EngineAdapter for Foreign {
        fn capabilities(&self) -> EngineCapabilitiesInfo {
            let c = self.0.capabilities();
            EngineCapabilitiesInfo {
                per_request_blocking: c.per_request_blocking,
                declarative_rules: c.declarative_rules,
                custom_dns: c.custom_dns,
                private_sessions: c.private_sessions,
                tab_audio: c.tab_audio,
            }
        }
        fn open_tab(&self, id: u64, private: bool) -> Result<(), AdapterError> {
            self.0.open_tab(TabId(id), private).map_err(err)
        }
        fn close_tab(&self, id: u64) -> Result<(), AdapterError> {
            self.0.close_tab(TabId(id)).map_err(err)
        }
        fn load_url(&self, id: u64, url: String) -> Result<(), AdapterError> {
            self.0.load_url(TabId(id), &url).map_err(err)
        }
        fn go_back(&self, id: u64) -> Result<(), AdapterError> {
            self.0.go_back(TabId(id)).map_err(err)
        }
        fn go_forward(&self, id: u64) -> Result<(), AdapterError> {
            self.0.go_forward(TabId(id)).map_err(err)
        }
        fn reload(&self, id: u64) -> Result<(), AdapterError> {
            self.0.reload(TabId(id)).map_err(err)
        }
        fn stop(&self, id: u64) -> Result<(), AdapterError> {
            self.0.stop(TabId(id)).map_err(err)
        }
        fn apply_privacy(&self, s: EnginePrivacyInfo) -> Result<(), AdapterError> {
            self.0
                .apply_privacy(EnginePrivacy {
                    block_third_party_cookies: s.block_third_party_cookies,
                    send_gpc: s.send_gpc,
                    https_only: s.https_only,
                })
                .map_err(err)
        }
        fn clear_website_data(&self) -> Result<(), AdapterError> {
            self.0.clear_website_data().map_err(err)
        }
        fn clear_site_data(&self, site: String) -> Result<(), AdapterError> {
            self.0.clear_site_data(&site).map_err(err)
        }
        fn find(&self, id: u64, request: FindRequestInfo) -> Result<(), AdapterError> {
            self.0.find(TabId(id), &request.into()).map_err(err)
        }
        fn set_zoom(&self, id: u64, percent: u16) -> Result<(), AdapterError> {
            self.0.set_zoom(TabId(id), percent).map_err(err)
        }
        fn set_muted(&self, id: u64, muted: bool) -> Result<(), AdapterError> {
            self.0.set_muted(TabId(id), muted).map_err(err)
        }
        fn set_desktop_mode(&self, id: u64, desktop: bool) -> Result<(), AdapterError> {
            self.0.set_desktop_mode(TabId(id), desktop).map_err(err)
        }
    }

    #[test]
    fn the_engine_bridge_keeps_the_port_contract() {
        let caps = EngineCapabilities {
            private_sessions: true,
            ..EngineCapabilities::default()
        };
        let bridge = EngineBridge(Arc::new(Foreign(FakeEngine::with_capabilities(caps))));
        conformance::engine(&bridge);
    }

    #[test]
    fn unexpected_foreign_errors_keep_no_text() {
        let e: AdapterError =
            uniffi::UnexpectedUniFFICallbackError::new("https://secret.example/").into();
        assert!(!e.to_string().contains("secret"));
    }
}
