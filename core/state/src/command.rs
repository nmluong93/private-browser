use pb_ports::TabId;

/// A user intent sent from the UI to the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Open a new tab, optionally private, optionally loading a URL, and focus it.
    OpenTab {
        /// URL to load, already cleaned by the caller.
        url: Option<String>,
        /// Use a non-persistent data store.
        private: bool,
    },
    /// Close a tab. If it was active, the nearest remaining tab becomes active.
    CloseTab(TabId),
    /// Focus a tab.
    ActivateTab(TabId),
    /// Load a URL in a tab.
    Navigate {
        /// Target tab.
        tab: TabId,
        /// URL to load, already cleaned by the caller.
        url: String,
    },
}

/// Work the engine must do after a command is applied, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Create the tab in the engine.
    OpenTab {
        /// Tab id.
        id: TabId,
        /// Private flag.
        private: bool,
    },
    /// Destroy the tab in the engine.
    CloseTab(TabId),
    /// Load a URL.
    LoadUrl(TabId, String),
}
