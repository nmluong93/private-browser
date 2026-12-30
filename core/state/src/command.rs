use pb_ports::TabId;

/// A tab to recreate from a saved session, already validated by the caller.
#[derive(Clone, PartialEq, Eq)]
pub struct RestoredTab {
    /// Page URL to load when the tab is first shown.
    pub url: String,
    /// Last known title, shown while the tab is a placeholder.
    pub title: Option<String>,
    /// Whether the tab was pinned.
    pub pinned: bool,
}

/// A user intent sent from the UI to the core.
#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    /// Open a new tab, optionally private, optionally loading a URL, and focus it.
    OpenTab {
        /// URL to load, already cleaned by the caller.
        url: Option<String>,
        /// Use a non-persistent data store.
        private: bool,
    },
    /// Close a tab. If it was active, the nearest remaining tab becomes active.
    /// Non-private tabs can be brought back with [`Command::ReopenClosedTab`].
    CloseTab(TabId),
    /// Focus a tab. A discarded tab is reopened in the engine and reloaded.
    ActivateTab(TabId),
    /// Load a URL the user chose in a tab; its address shows at once.
    Navigate {
        /// Target tab.
        tab: TabId,
        /// URL to load, already cleaned by the caller.
        url: String,
    },
    /// Load a URL that the page in the tab asked for (a link, a script).
    /// Like [`Command::Navigate`], but the tab keeps showing the page's own
    /// address until the engine shows the new page, so a page cannot stand
    /// under an address it does not have.
    NavigateFromPage {
        /// Target tab.
        tab: TabId,
        /// URL to load, already cleaned by the caller.
        url: String,
    },
    /// Go one page back in the tab's history.
    GoBack(TabId),
    /// Go one page forward in the tab's history.
    GoForward(TabId),
    /// Reload the tab's page.
    Reload(TabId),
    /// Stop loading the tab's page.
    Stop(TabId),
    /// Reopen the most recently closed non-private tabs at their old
    /// positions: the last tab closed alone, or every tab one
    /// [`Command::CloseOtherTabs`], [`Command::CloseTabsToRight`] or
    /// [`Command::CloseTabs`] closed.
    ReopenClosedTab,
    /// Reopen one tab from [`crate::BrowserState::recently_closed`], by
    /// its position in that list (0 is the most recent), focused and
    /// loaded. The rest of its batch stays closed.
    ReopenClosedTabAt(usize),
    /// Forget every closed tab ("Clear recently closed").
    ClearClosedTabs,
    /// Ask for desktop or default pages in a tab ("Request desktop
    /// site", ADR 0028); the page reloads.
    SetDesktopMode {
        /// Tab.
        tab: TabId,
        /// Desktop pages.
        desktop: bool,
    },
    /// Mute or unmute a tab (ADR 0027).
    SetTabMuted {
        /// Tab.
        tab: TabId,
        /// Muted.
        muted: bool,
    },
    /// Move a tab to another position. Pinned tabs stay before the others,
    /// so the position is kept within the tab's own group.
    MoveTab {
        /// Tab to move.
        tab: TabId,
        /// New position in the tab strip, clamped to the tab's group.
        to: usize,
    },
    /// Pin or unpin a tab. A pinned tab moves to the end of the pinned
    /// group, an unpinned one to the start of the others.
    SetTabPinned {
        /// Target tab.
        tab: TabId,
        /// Pin (`true`) or unpin.
        pinned: bool,
    },
    /// Open a copy of a tab's page next to it, with the same private flag,
    /// and focus it. The copy is not pinned.
    DuplicateTab(TabId),
    /// Close every unpinned tab except this one, and focus it. Undone in
    /// one step by [`Command::ReopenClosedTab`].
    CloseOtherTabs(TabId),
    /// Close every unpinned tab after this one. Undone in one step by
    /// [`Command::ReopenClosedTab`].
    CloseTabsToRight(TabId),
    /// Close these tabs (ids no longer open are skipped), undone in one
    /// step by [`Command::ReopenClosedTab`]. Only the last
    /// [`crate::MAX_CLOSED_TABS`] closed can be reopened, so shells confirm
    /// before closing more at once. If the active tab closes, the tab that
    /// slid into its place is focused.
    CloseTabs(Vec<TabId>),
    /// Find text in the tab's page (ADR 0025). An empty query ends the
    /// search; a longer one than [`crate::MAX_FIND_QUERY_CHARS`] is cut.
    FindInPage {
        /// Tab.
        tab: TabId,
        /// What the user typed.
        query: String,
    },
    /// Highlight the next match of the tab's search.
    FindNext(TabId),
    /// Highlight the previous match of the tab's search.
    FindPrevious(TabId),
    /// End the tab's search and remove the highlights.
    StopFinding(TabId),
    /// Close every private tab at once ("leave private browsing").
    CloseAllPrivateTabs,
    /// Drop a background tab's engine view to save memory, keeping it as a
    /// placeholder that reloads when activated.
    DiscardTab(TabId),
    /// Discard every background tab that is not private (on memory
    /// pressure). Private tabs keep their view: reloading them would lose
    /// their session.
    DiscardBackgroundTabs,
    /// Erase everything ("Burn"): delete the engine's website data
    /// (cookies, caches, site storage), close every tab and forget the
    /// closed-tab list. Nothing can be reopened afterwards. The shell also
    /// clears history and the saved session (see `pb-api`).
    Burn,
    /// Append tabs from a saved session as placeholders and focus one of
    /// them; only the focused tab is loaded.
    RestoreTabs {
        /// Tabs in display order.
        tabs: Vec<RestoredTab>,
        /// Index in `tabs` of the tab to focus.
        active: Option<usize>,
    },
}

/// Work the engine must do after a command is applied, in order.
#[derive(Clone, PartialEq, Eq)]
pub enum Effect {
    /// Delete the engine's persistent website data. [`Command::Burn`]
    /// emits it first (if it fails, the burn fails) and again last, after
    /// the tabs that could write new data are closed.
    ClearWebsiteData,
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
    /// Go back in history.
    GoBack(TabId),
    /// Go forward in history.
    GoForward(TabId),
    /// Reload.
    Reload(TabId),
    /// Stop loading.
    Stop(TabId),
    /// A find-in-page step.
    Find(TabId, pb_ports::FindRequest),
    /// Mute or unmute the tab's view.
    SetMuted(TabId, bool),
    /// Ask for desktop or default pages in the tab's view.
    SetDesktopMode(TabId, bool),
}

// URLs and titles are user data: Debug output shows ids only.
impl std::fmt::Debug for RestoredTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RestoredTab")
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OpenTab { url, private } => {
                write!(f, "OpenTab(url: {}, private: {private})", url.is_some())
            }
            Self::CloseTab(t) => write!(f, "CloseTab({})", t.0),
            Self::ActivateTab(t) => write!(f, "ActivateTab({})", t.0),
            Self::Navigate { tab, .. } => write!(f, "Navigate({})", tab.0),
            Self::NavigateFromPage { tab, .. } => write!(f, "NavigateFromPage({})", tab.0),
            Self::GoBack(t) => write!(f, "GoBack({})", t.0),
            Self::GoForward(t) => write!(f, "GoForward({})", t.0),
            Self::Reload(t) => write!(f, "Reload({})", t.0),
            Self::Stop(t) => write!(f, "Stop({})", t.0),
            Self::ReopenClosedTab => f.write_str("ReopenClosedTab"),
            Self::ReopenClosedTabAt(i) => write!(f, "ReopenClosedTabAt({i})"),
            Self::ClearClosedTabs => f.write_str("ClearClosedTabs"),
            Self::SetTabMuted { tab, muted } => write!(f, "SetTabMuted({}, {muted})", tab.0),
            Self::SetDesktopMode { tab, desktop } => {
                write!(f, "SetDesktopMode({}, {desktop})", tab.0)
            }
            Self::MoveTab { tab, to } => write!(f, "MoveTab({}, to: {to})", tab.0),
            Self::SetTabPinned { tab, pinned } => {
                write!(f, "SetTabPinned({}, {pinned})", tab.0)
            }
            Self::DuplicateTab(t) => write!(f, "DuplicateTab({})", t.0),
            Self::CloseOtherTabs(t) => write!(f, "CloseOtherTabs({})", t.0),
            Self::CloseTabsToRight(t) => write!(f, "CloseTabsToRight({})", t.0),
            Self::CloseTabs(t) => write!(f, "CloseTabs({} tabs)", t.len()),
            Self::FindInPage { tab, .. } => write!(f, "FindInPage({})", tab.0),
            Self::FindNext(t) => write!(f, "FindNext({})", t.0),
            Self::FindPrevious(t) => write!(f, "FindPrevious({})", t.0),
            Self::StopFinding(t) => write!(f, "StopFinding({})", t.0),
            Self::CloseAllPrivateTabs => f.write_str("CloseAllPrivateTabs"),
            Self::DiscardTab(t) => write!(f, "DiscardTab({})", t.0),
            Self::DiscardBackgroundTabs => f.write_str("DiscardBackgroundTabs"),
            Self::Burn => f.write_str("Burn"),
            Self::RestoreTabs { tabs, active } => {
                write!(f, "RestoreTabs({} tabs, active: {active:?})", tabs.len())
            }
        }
    }
}

impl std::fmt::Debug for Effect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ClearWebsiteData => f.write_str("ClearWebsiteData"),
            Self::OpenTab { id, private } => write!(f, "OpenTab({}, private: {private})", id.0),
            Self::CloseTab(t) => write!(f, "CloseTab({})", t.0),
            Self::LoadUrl(t, _) => write!(f, "LoadUrl({})", t.0),
            Self::GoBack(t) => write!(f, "GoBack({})", t.0),
            Self::GoForward(t) => write!(f, "GoForward({})", t.0),
            Self::Reload(t) => write!(f, "Reload({})", t.0),
            Self::Stop(t) => write!(f, "Stop({})", t.0),
            Self::Find(t, r) => write!(f, "Find({}, {r:?})", t.0),
            Self::SetMuted(t, m) => write!(f, "SetMuted({}, {m})", t.0),
            Self::SetDesktopMode(t, d) => write!(f, "SetDesktopMode({}, {d})", t.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_urls_and_titles() {
        let secret = "https://secret.example/private-page";
        let shown = format!(
            "{:?} {:?} {:?}",
            Command::Navigate {
                tab: TabId(1),
                url: secret.into()
            },
            Effect::LoadUrl(TabId(1), secret.into()),
            Command::RestoreTabs {
                tabs: vec![RestoredTab {
                    url: secret.into(),
                    title: Some("Secret title".into()),
                    pinned: true,
                }],
                active: Some(0)
            }
        );
        assert!(!shown.contains("secret"), "{shown}");
        assert!(!shown.contains("Secret"), "{shown}");
    }
}
