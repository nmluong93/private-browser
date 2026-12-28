/// What a web engine can do, as reported by its shell.
///
/// The core picks strategies from these flags and never checks which
/// platform it runs on (rule 5 in `CLAUDE.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EngineCapabilities {
    /// The engine can ask the core about each network request before it is sent
    /// (GeckoView extension, WebView2 `WebResourceRequested`).
    pub per_request_blocking: bool,
    /// The engine accepts precompiled declarative block rules
    /// (WebKit content-rule lists).
    pub declarative_rules: bool,
    /// The engine can resolve page loads through a custom DNS (e.g. DoH).
    pub custom_dns: bool,
    /// The engine supports non-persistent (private) data stores per tab.
    pub private_sessions: bool,
    /// The engine reports which tabs play sound and can mute a tab
    /// (`set_muted`, `EngineEvent::AudioChanged`; ADR 0027).
    pub tab_audio: bool,
}
