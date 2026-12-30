#![forbid(unsafe_code)]
//! The user actions the shell sends ([`BrowserCommand`]), and their
//! conversion to the core's commands. No logic lives here.

use pb_api as api;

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
    /// Load a URL the page in the tab asked for: the tab keeps the page's
    /// own address until the new page shows.
    NavigateFromPage {
        /// Tab.
        tab: u64,
        /// Address, untrusted.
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
    /// Reopen the last closed tab, or every tab the last "close other
    /// tabs" or "close tabs to the right" closed.
    ReopenClosedTab,
    /// Reopen one tab from `BrowserCore::recently_closed`, by its position
    /// in that list (0 is the most recent), focused and loaded.
    ReopenClosedTabAt {
        /// Position in the list.
        position: u32,
    },
    /// Forget every closed tab ("Clear recently closed").
    ClearClosedTabs,
    /// "Request desktop site" on or off; the page reloads in the new mode
    /// and the tab keeps it for later pages.
    SetDesktopMode {
        /// Tab.
        tab: u64,
        /// Desktop pages.
        desktop: bool,
    },
    /// Mute or unmute a tab; it stays muted across pages.
    SetTabMuted {
        /// Tab.
        tab: u64,
        /// Muted.
        muted: bool,
    },
    /// Move a tab within its group (pinned or not).
    MoveTab {
        /// Tab.
        tab: u64,
        /// New position in the tab strip.
        to: u32,
    },
    /// Pin or unpin a tab.
    SetTabPinned {
        /// Tab.
        tab: u64,
        /// Pin or unpin.
        pinned: bool,
    },
    /// Open a copy of a tab next to it.
    DuplicateTab {
        /// Tab.
        tab: u64,
    },
    /// Close every unpinned tab but this one.
    CloseOtherTabs {
        /// Tab.
        tab: u64,
    },
    /// Close every unpinned tab after this one.
    CloseTabsToRight {
        /// Tab.
        tab: u64,
    },
    /// Close these tabs (a multi-selection), undone in one step by
    /// `ReopenClosedTab`. Only the last 25 closed tabs can be reopened, so
    /// confirm before closing more at once. At most `MAX_TABS` ids are
    /// read.
    CloseTabs {
        /// Tabs.
        tabs: Vec<u64>,
    },
    /// Find text in the tab's page; the matches show in
    /// `TabInfo::find`. An empty query ends the search.
    FindInPage {
        /// Tab.
        tab: u64,
        /// What the user typed (cut to `MAX_FIND_QUERY_CHARS`).
        query: String,
    },
    /// Highlight the next match.
    FindNext {
        /// Tab.
        tab: u64,
    },
    /// Highlight the previous match.
    FindPrevious {
        /// Tab.
        tab: u64,
    },
    /// End the search and remove the highlights.
    StopFinding {
        /// Tab.
        tab: u64,
    },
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
            BrowserCommand::NavigateFromPage { tab, url } => {
                Self::NavigateFromPage { tab: T(tab), url }
            }
            BrowserCommand::GoBack { tab } => Self::GoBack(T(tab)),
            BrowserCommand::GoForward { tab } => Self::GoForward(T(tab)),
            BrowserCommand::Reload { tab } => Self::Reload(T(tab)),
            BrowserCommand::Stop { tab } => Self::Stop(T(tab)),
            BrowserCommand::ReopenClosedTab => Self::ReopenClosedTab,
            BrowserCommand::ReopenClosedTabAt { position } => {
                Self::ReopenClosedTabAt(usize::try_from(position).unwrap_or(usize::MAX))
            }
            BrowserCommand::ClearClosedTabs => Self::ClearClosedTabs,
            BrowserCommand::SetTabMuted { tab, muted } => Self::SetTabMuted { tab: T(tab), muted },
            BrowserCommand::SetDesktopMode { tab, desktop } => Self::SetDesktopMode {
                tab: T(tab),
                desktop,
            },
            BrowserCommand::MoveTab { tab, to } => Self::MoveTab {
                tab: T(tab),
                // u32 always fits; clamped to the strip anyway.
                to: usize::try_from(to).unwrap_or(usize::MAX),
            },
            BrowserCommand::SetTabPinned { tab, pinned } => Self::SetTabPinned {
                tab: T(tab),
                pinned,
            },
            BrowserCommand::DuplicateTab { tab } => Self::DuplicateTab(T(tab)),
            BrowserCommand::CloseOtherTabs { tab } => Self::CloseOtherTabs(T(tab)),
            BrowserCommand::CloseTabsToRight { tab } => Self::CloseTabsToRight(T(tab)),
            BrowserCommand::CloseTabs { tabs } => {
                Self::CloseTabs(tabs.into_iter().take(api::MAX_TABS).map(T).collect())
            }
            BrowserCommand::FindInPage { tab, query } => Self::FindInPage { tab: T(tab), query },
            BrowserCommand::FindNext { tab } => Self::FindNext(T(tab)),
            BrowserCommand::FindPrevious { tab } => Self::FindPrevious(T(tab)),
            BrowserCommand::StopFinding { tab } => Self::StopFinding(T(tab)),
            BrowserCommand::CloseAllPrivateTabs => Self::CloseAllPrivateTabs,
            BrowserCommand::Burn => Self::Burn,
            BrowserCommand::DiscardTab { tab } => Self::DiscardTab(T(tab)),
        }
    }
}

impl std::fmt::Debug for BrowserCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", api::Command::from(self.clone()))
    }
}
