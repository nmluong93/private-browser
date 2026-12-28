//! The shared port fakes, exposed through the foreign adapter traits the
//! way a Swift or Kotlin shell implements them.

#![allow(dead_code)]

use std::sync::Arc;

use pb_api::{EngineCapabilities, EnginePort, PortError, RulePayload, ShieldsTarget, TabId};
use pb_ffi::{
    AdapterError, EngineAdapter, EngineCapabilitiesInfo, EnginePrivacyInfo, RuleFormatKind,
    ShieldsAdapter,
};
use pb_ports::fakes::{FakeEngine, SimulatedGeckoTarget, SimulatedWebKitTarget};

fn to_adapter(e: PortError) -> AdapterError {
    match e {
        PortError::UnknownTab(id) => AdapterError::UnknownTab { id },
        PortError::Unsupported => AdapterError::Unsupported,
        PortError::Platform(reason) => AdapterError::Platform { reason },
    }
}

/// [`FakeEngine`] as an [`EngineAdapter`].
pub struct EngineFake(pub Arc<FakeEngine>);

impl EngineAdapter for EngineFake {
    fn capabilities(&self) -> EngineCapabilitiesInfo {
        let c: EngineCapabilities = self.0.capabilities();
        EngineCapabilitiesInfo {
            per_request_blocking: c.per_request_blocking,
            declarative_rules: c.declarative_rules,
            custom_dns: c.custom_dns,
            private_sessions: c.private_sessions,
            tab_audio: c.tab_audio,
        }
    }
    fn open_tab(&self, id: u64, private: bool) -> Result<(), AdapterError> {
        self.0.open_tab(TabId(id), private).map_err(to_adapter)
    }
    fn close_tab(&self, id: u64) -> Result<(), AdapterError> {
        self.0.close_tab(TabId(id)).map_err(to_adapter)
    }
    fn load_url(&self, id: u64, url: String) -> Result<(), AdapterError> {
        self.0.load_url(TabId(id), &url).map_err(to_adapter)
    }
    fn go_back(&self, id: u64) -> Result<(), AdapterError> {
        self.0.go_back(TabId(id)).map_err(to_adapter)
    }
    fn go_forward(&self, id: u64) -> Result<(), AdapterError> {
        self.0.go_forward(TabId(id)).map_err(to_adapter)
    }
    fn reload(&self, id: u64) -> Result<(), AdapterError> {
        self.0.reload(TabId(id)).map_err(to_adapter)
    }
    fn stop(&self, id: u64) -> Result<(), AdapterError> {
        self.0.stop(TabId(id)).map_err(to_adapter)
    }
    fn apply_privacy(&self, s: EnginePrivacyInfo) -> Result<(), AdapterError> {
        self.0
            .apply_privacy(pb_api::EnginePrivacy {
                block_third_party_cookies: s.block_third_party_cookies,
                send_gpc: s.send_gpc,
                https_only: s.https_only,
            })
            .map_err(to_adapter)
    }
    fn clear_website_data(&self) -> Result<(), AdapterError> {
        self.0.clear_website_data().map_err(to_adapter)
    }
    fn clear_site_data(&self, site: String) -> Result<(), AdapterError> {
        self.0.clear_site_data(&site).map_err(to_adapter)
    }
    fn find(&self, id: u64, request: pb_ffi::FindRequestInfo) -> Result<(), AdapterError> {
        self.0
            .find(pb_api::TabId(id), &request.into())
            .map_err(to_adapter)
    }
    fn set_zoom(&self, id: u64, percent: u16) -> Result<(), AdapterError> {
        self.0
            .set_zoom(pb_api::TabId(id), percent)
            .map_err(to_adapter)
    }
    fn set_muted(&self, id: u64, muted: bool) -> Result<(), AdapterError> {
        self.0
            .set_muted(pb_api::TabId(id), muted)
            .map_err(to_adapter)
    }
    fn set_desktop_mode(&self, id: u64, desktop: bool) -> Result<(), AdapterError> {
        self.0
            .set_desktop_mode(pb_api::TabId(id), desktop)
            .map_err(to_adapter)
    }
}

/// [`SimulatedWebKitTarget`] as a [`ShieldsAdapter`].
pub struct WebKitFake(pub Arc<SimulatedWebKitTarget>);

impl ShieldsAdapter for WebKitFake {
    fn accepted_formats(&self) -> Vec<RuleFormatKind> {
        vec![RuleFormatKind::WebKitContentRules]
    }
    fn apply(&self, format: RuleFormatKind, rules: Vec<u8>) -> Result<(), AdapterError> {
        self.0
            .apply(&RulePayload {
                format: format.into(),
                bytes: rules,
            })
            .map_err(to_adapter)
    }
}

/// [`SimulatedGeckoTarget`] as a [`ShieldsAdapter`] (GeckoView's built-in
/// extension loading DNR rules).
pub struct GeckoFake(pub Arc<SimulatedGeckoTarget>);

impl ShieldsAdapter for GeckoFake {
    fn accepted_formats(&self) -> Vec<RuleFormatKind> {
        vec![RuleFormatKind::GeckoExtension]
    }
    fn apply(&self, format: RuleFormatKind, rules: Vec<u8>) -> Result<(), AdapterError> {
        self.0
            .apply(&RulePayload {
                format: format.into(),
                bytes: rules,
            })
            .map_err(to_adapter)
    }
}

/// A per-request engine's shields adapter.
pub struct PerRequestFake;

impl ShieldsAdapter for PerRequestFake {
    fn accepted_formats(&self) -> Vec<RuleFormatKind> {
        vec![RuleFormatKind::PerRequestMatcher]
    }
    fn apply(&self, _: RuleFormatKind, _: Vec<u8>) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
}

pub fn caps(per_request: bool) -> EngineCapabilities {
    EngineCapabilities {
        per_request_blocking: per_request,
        declarative_rules: !per_request,
        private_sessions: true,
        tab_audio: true,
        ..EngineCapabilities::default()
    }
}
