use crate::{EngineCapabilities, PortError};

/// Identifier of a tab, allocated by the core and passed to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// The web engine adapter implemented by each shell (WKWebView, GeckoView, ...).
///
/// # Contract
/// - [`capabilities`](Self::capabilities) is constant for the adapter's lifetime.
/// - `open_tab` with an id that is already open returns `Ok(())` and changes nothing.
/// - `close_tab` and `load_url` on an unknown id return [`PortError::UnknownTab`].
/// - `open_tab(.., private = true)` must use a non-persistent data store; if the
///   engine cannot, `capabilities().private_sessions` must be `false` and the
///   call returns [`PortError::Unsupported`].
/// - URLs passed in have already been cleaned by the core; adapters must not log them.
pub trait EnginePort: Send + Sync {
    /// Features this engine supports.
    fn capabilities(&self) -> EngineCapabilities;
    /// Create a tab with the given id.
    fn open_tab(&self, id: TabId, private: bool) -> Result<(), PortError>;
    /// Destroy a tab and release its resources.
    fn close_tab(&self, id: TabId) -> Result<(), PortError>;
    /// Navigate a tab to `url`.
    fn load_url(&self, id: TabId, url: &str) -> Result<(), PortError>;
}
