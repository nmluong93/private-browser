#![forbid(unsafe_code)]
//! The address bar's drop-down rows and inline completion (ADR 0022).

use pb_api::{AddressRow, AddressRows, Suggestion, TabId};

use crate::{BrowserCore, SuggestionInfo};

/// One row of the address bar's drop-down.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AddressRowInfo {
    /// What Enter does: load the typed address.
    Go {
        /// The prepared URL.
        url: String,
    },
    /// What Enter does: search with the chosen engine.
    Search {
        /// The results URL.
        url: String,
    },
    /// The page is open in another tab of this window's mode.
    SwitchToTab {
        /// Tab to activate.
        tab: u64,
        /// Its address.
        url: String,
        /// Its title.
        title: Option<String>,
    },
    /// A page from history or bookmarks.
    Page {
        /// Address to load.
        url: String,
        /// Title to show.
        title: Option<String>,
        /// The page is bookmarked.
        bookmarked: bool,
    },
}

/// The drop-down for one keystroke.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddressBarInfo {
    /// Rows, best first; the first is what Enter does when there is one.
    pub rows: Vec<AddressRowInfo>,
    /// The input plus the rest of a host to show selected, while the user
    /// types forward.
    pub completion: Option<String>,
}

// Addresses and titles are user data: Debug shows the type only.
impl std::fmt::Debug for AddressRowInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AddressRowInfo")
    }
}

impl std::fmt::Debug for AddressBarInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AddressBarInfo")
    }
}

impl From<AddressRow> for AddressRowInfo {
    fn from(r: AddressRow) -> Self {
        match r {
            AddressRow::Go { url } => Self::Go { url },
            AddressRow::Search { url } => Self::Search { url },
            AddressRow::SwitchToTab { tab, url, title } => Self::SwitchToTab {
                tab: tab.0,
                url,
                title,
            },
            AddressRow::Page {
                url,
                title,
                bookmarked,
            } => Self::Page {
                url,
                title,
                bookmarked,
            },
        }
    }
}

#[uniffi::export]
impl BrowserCore {
    /// The address bar's drop-down for `input`, typed in a window of the
    /// given mode while `current_tab` is shown. Pass the suggestions
    /// `BrowserData::suggest` returned for the same input. Safe per
    /// keystroke on the UI thread.
    pub fn address_bar_rows(
        &self,
        input: String,
        private: bool,
        current_tab: Option<u64>,
        saved: Vec<SuggestionInfo>,
        limit: u32,
    ) -> AddressBarInfo {
        let saved = suggestions(saved);
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        self.lock()
            .address_bar_rows(&input, private, current_tab.map(TabId), &saved, limit)
            .into()
    }

    /// `address_bar_rows` without a completion, for after the user deletes
    /// text or refuses one: Enter does exactly what was typed.
    pub fn address_bar_rows_as_typed(
        &self,
        input: String,
        private: bool,
        current_tab: Option<u64>,
        saved: Vec<SuggestionInfo>,
        limit: u32,
    ) -> AddressBarInfo {
        let saved = suggestions(saved);
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        self.lock()
            .address_bar_rows_as_typed(&input, private, current_tab.map(TabId), &saved, limit)
            .into()
    }

    /// The rows before anything is typed: the pages last visited, from
    /// `BrowserData::history`. None in private windows.
    pub fn address_bar_recent(
        &self,
        private: bool,
        current_tab: Option<u64>,
        history: Vec<SuggestionInfo>,
        limit: u32,
    ) -> Vec<AddressRowInfo> {
        let history = suggestions(history);
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        self.lock()
            .address_bar_recent(private, current_tab.map(TabId), &history, limit)
            .into_iter()
            .map(Into::into)
            .collect()
    }
}

fn suggestions(saved: Vec<SuggestionInfo>) -> Vec<Suggestion> {
    saved
        .into_iter()
        .map(|s| Suggestion {
            url: s.url,
            title: s.title,
            bookmarked: s.bookmarked,
        })
        .collect()
}

impl From<AddressRows> for AddressBarInfo {
    fn from(rows: AddressRows) -> Self {
        Self {
            rows: rows.rows.into_iter().map(Into::into).collect(),
            completion: rows.completion,
        }
    }
}
