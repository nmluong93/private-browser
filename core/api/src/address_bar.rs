//! The address bar's drop-down (ADR 0022): what Enter does, open tabs to
//! switch to, saved pages, and the inline completion, merged and ranked in
//! the core so every shell shows the same rows.

use pb_data::Suggestion;
use pb_ports::TabId;
use pb_privacy::{AddressInput, interpret_input};
use pb_state::{MAX_TAB_QUERY_BYTES, MAX_TABS};

use crate::Core;

/// Most "switch to tab" rows, so saved pages still show.
pub const MAX_TAB_ROWS: usize = 3;

/// Most saved pages looked at per keystroke.
pub const MAX_SAVED_ROWS: usize = 32;

/// One row of the address bar's drop-down.
#[derive(Clone, PartialEq, Eq)]
pub enum AddressRow {
    /// What Enter does: load the typed address.
    Go {
        /// The prepared URL.
        url: String,
    },
    /// What Enter does: search for the input with the chosen engine.
    Search {
        /// The results URL.
        url: String,
    },
    /// The page is already open in another tab of this window's mode.
    SwitchToTab {
        /// Tab to activate.
        tab: TabId,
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

impl AddressRow {
    /// The address the row leads to.
    pub fn url(&self) -> &str {
        match self {
            Self::Go { url }
            | Self::Search { url }
            | Self::SwitchToTab { url, .. }
            | Self::Page { url, .. } => url,
        }
    }
}

// Rows hold addresses and titles: Debug shows the kind only.
impl std::fmt::Debug for AddressRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Go { .. } => "Go",
            Self::Search { .. } => "Search",
            Self::SwitchToTab { .. } => "SwitchToTab",
            Self::Page { .. } => "Page",
        })
    }
}

/// The drop-down for one keystroke.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AddressRows {
    /// Rows, best first. The first is what Enter does, when the input
    /// can be loaded or searched.
    pub rows: Vec<AddressRow>,
    /// Inline completion: the input followed by the rest of a host the
    /// user has open or saved (`git` gives `github.com/`). The shell shows
    /// the added part selected, and only while the user types forward.
    pub completion: Option<String>,
}

impl std::fmt::Debug for AddressRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddressRows")
            .field("rows", &self.rows)
            .field("has_completion", &self.completion.is_some())
            .finish()
    }
}

impl Core {
    /// The address bar's drop-down for `input`, typed in a window of the
    /// given mode while `current` is shown. `saved` are the store's
    /// suggestions for the same input (`DataStore::suggest`), best first;
    /// only the first [`MAX_SAVED_ROWS`] are looked at.
    ///
    /// Order: what Enter does, then up to [`MAX_TAB_ROWS`] open tabs of
    /// the same mode (never the current one; tabs whose host starts with
    /// the input first), then saved pages. A saved page open in a tab
    /// becomes a "switch to tab" row. No address is shown twice, except
    /// that a typed address already open keeps both its Enter row and
    /// its "switch to tab" row. At most `limit` rows. Private and normal
    /// tabs never mix. Per keystroke: no I/O.
    ///
    /// When there is a [`completion`](AddressRows::completion), the Enter
    /// row loads the completed address, so Enter does what the field
    /// shows.
    pub fn address_bar_rows(
        &self,
        input: &str,
        private: bool,
        current: Option<TabId>,
        saved: &[Suggestion],
        limit: usize,
    ) -> AddressRows {
        self.rows_for(input, private, current, saved, limit, true)
    }

    /// [`address_bar_rows`](Self::address_bar_rows) for exactly what was
    /// typed: never a completion, so the Enter row is `input` itself. For
    /// after the user deletes text, or refuses a completion.
    pub fn address_bar_rows_as_typed(
        &self,
        input: &str,
        private: bool,
        current: Option<TabId>,
        saved: &[Suggestion],
        limit: usize,
    ) -> AddressRows {
        self.rows_for(input, private, current, saved, limit, false)
    }

    /// The drop-down before anything is typed: the last visited pages, as
    /// `history` has them, without the page `current` shows. None in
    /// private windows, where nobody should see what was open before.
    pub fn address_bar_recent(
        &self,
        private: bool,
        current: Option<TabId>,
        history: &[Suggestion],
        limit: usize,
    ) -> Vec<AddressRow> {
        if private {
            return Vec::new();
        }
        let here = current
            .and_then(|id| self.state.tab(id))
            .and_then(|t| t.url.as_deref());
        history
            .iter()
            .filter(|s| Some(s.url.as_str()) != here)
            .take(limit.min(MAX_SAVED_ROWS))
            .map(|s| AddressRow::Page {
                url: s.url.clone(),
                title: s.title.clone(),
                bookmarked: s.bookmarked,
            })
            .collect()
    }

    fn rows_for(
        &self,
        input: &str,
        private: bool,
        current: Option<TabId>,
        saved: &[Suggestion],
        limit: usize,
        completing: bool,
    ) -> AddressRows {
        if limit == 0 {
            return AddressRows::default();
        }
        let saved = &saved[..saved.len().min(MAX_SAVED_ROWS)];
        let tab_rows = self.tab_rows(input, private, current);
        let mut rest: Vec<AddressRow> = Vec::with_capacity(tab_rows.len() + saved.len());
        rest.extend(tab_rows);
        let state = &self.state;
        for s in saved {
            if shown(&rest, &s.url) {
                continue;
            }
            let open = state.tabs().iter().find(|t| {
                t.private == private && Some(t.id) != current && t.url.as_deref() == Some(&s.url)
            });
            rest.push(match open {
                Some(t) => AddressRow::SwitchToTab {
                    tab: t.id,
                    url: s.url.clone(),
                    title: t.title.clone().or_else(|| s.title.clone()),
                },
                None => AddressRow::Page {
                    url: s.url.clone(),
                    title: s.title.clone(),
                    bookmarked: s.bookmarked,
                },
            });
        }
        // From all candidates, before the limit cuts any.
        let completion = completing.then(|| complete(input, &rest)).flatten();
        let typed = completion.as_deref().unwrap_or(input);
        let enter = match interpret_input(typed, &self.policy) {
            Ok(AddressInput::Url(url)) => Some(AddressRow::Go { url }),
            Ok(AddressInput::Search(url)) => Some(AddressRow::Search { url }),
            // Nothing to load (empty, or a refused scheme): no Enter row.
            Err(_) => None,
        };
        let mut rows = Vec::with_capacity(limit.min(rest.len() + 1));
        if let Some(enter) = enter {
            // A page row for the same address adds nothing; an open tab
            // does (switch instead of opening a copy).
            rest.retain(|r| !matches!(r, AddressRow::Page { url, .. } if url == enter.url()));
            rows.push(enter);
        }
        rows.extend(rest);
        rows.truncate(limit);
        AddressRows { rows, completion }
    }

    /// Up to [`MAX_TAB_ROWS`] open tabs matching `input`, distinct by
    /// address, those whose host starts with the input first.
    fn tab_rows(&self, input: &str, private: bool, current: Option<TabId>) -> Vec<AddressRow> {
        let state = &self.state;
        let mut found: Vec<(bool, AddressRow)> = Vec::with_capacity(MAX_TAB_ROWS);
        let mut late: Vec<AddressRow> = Vec::new();
        for id in state.find_tabs(input, Some(private), MAX_TABS) {
            if Some(id) == current {
                continue;
            }
            let Some(t) = state.tab(id) else { continue };
            let Some(url) = &t.url else { continue };
            if found.iter().any(|(_, r)| r.url() == url) || late.iter().any(|r| r.url() == url) {
                continue;
            }
            let row = AddressRow::SwitchToTab {
                tab: id,
                url: url.clone(),
                title: t.title.clone(),
            };
            if host_starts_with(url, input) {
                found.push((true, row));
                if found.len() == MAX_TAB_ROWS {
                    break;
                }
            } else if late.len() < MAX_TAB_ROWS {
                late.push(row);
            }
        }
        let mut rows: Vec<AddressRow> = found.into_iter().map(|(_, r)| r).collect();
        rows.extend(late);
        rows.truncate(MAX_TAB_ROWS);
        rows
    }
}

fn shown(rows: &[AddressRow], url: &str) -> bool {
    rows.iter().any(|r| r.url() == url)
}

/// The host and port of a stored web address, borrowed: after `://`, up
/// to the path, query or fragment. `None` for anything else, for IPv6
/// literals (not worth completing) and for addresses with user info
/// (never completed: `user@` would read as part of the host).
fn host_of(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.starts_with('[') || authority.contains('@') {
        return None;
    }
    Some(authority)
}

fn host_starts_with(url: &str, input: &str) -> bool {
    host_of(url).is_some_and(|h| completes(h, input).is_some())
}

/// The candidate host as completed for `input`: matched without `www.`
/// first, then with it (so `ww` still reaches `www.` hosts).
fn completes<'h>(host: &'h str, input: &str) -> Option<&'h str> {
    // Hosts are stored ASCII (punycode): non-ASCII input never matches,
    // and must not be sliced by bytes.
    if !input.is_ascii() {
        return None;
    }
    let bare = host.strip_prefix("www.").unwrap_or(host);
    let wants_www = input
        .as_bytes()
        .get(..4)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"www."));
    let prefix_of = |h: &'h str| {
        (h.len() > input.len()
            && h.is_char_boundary(input.len())
            && h.as_bytes()[..input.len()].eq_ignore_ascii_case(input.as_bytes()))
        .then_some(h)
    };
    if wants_www {
        prefix_of(host)
    } else {
        prefix_of(bare).or_else(|| prefix_of(host))
    }
}

/// Inline completion of a host prefix, from the rows in order.
fn complete(input: &str, rows: &[AddressRow]) -> Option<String> {
    // Only a bare host prefix: no spaces, paths, schemes or ports.
    if input.is_empty()
        || input.len() > MAX_TAB_QUERY_BYTES
        || !input.is_ascii()
        || input
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b"/:?#@".contains(&b))
    {
        return None;
    }
    rows.iter()
        .filter(|r| matches!(r, AddressRow::SwitchToTab { .. } | AddressRow::Page { .. }))
        .filter_map(|r| host_of(r.url()))
        .find_map(|h| completes(h, input))
        .map(|h| {
            let mut out = String::with_capacity(h.len() + 1);
            out.push_str(input);
            out.push_str(&h[input.len()..]);
            out.push('/');
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str) -> AddressRow {
        AddressRow::Page {
            url: url.into(),
            title: None,
            bookmarked: false,
        }
    }

    #[test]
    fn hosts_are_borrowed_from_web_addresses_only() {
        assert_eq!(host_of("https://github.com/x?y#z"), Some("github.com"));
        assert_eq!(host_of("http://localhost:8080/"), Some("localhost:8080"));
        assert_eq!(host_of("https://bob:pw@host.example/"), None);
        assert_eq!(host_of("https://bob@host.example/"), None);
        assert_eq!(host_of("http://[::1]/"), None);
        assert_eq!(host_of("file:///etc"), None);
        assert_eq!(host_of("https:///"), None);
    }

    #[test]
    fn completion_finishes_a_host_and_keeps_the_typed_case() {
        let rows = [
            page("https://www.github.com/nm"),
            page("https://gitlab.com/"),
        ];
        assert_eq!(complete("Git", &rows).as_deref(), Some("Github.com/"));
        assert_eq!(complete("www.g", &rows).as_deref(), Some("www.github.com/"));
        assert_eq!(complete("gitl", &rows).as_deref(), Some("gitlab.com/"));
        assert_eq!(complete("ww", &rows).as_deref(), Some("www.github.com/"));
        let local = [page("http://localhost:3000/app")];
        assert_eq!(complete("loc", &local).as_deref(), Some("localhost:3000/"));
        let creds = [page("https://bob:pw@bank.example/")];
        assert_eq!(complete("bo", &creds), None);
        assert_eq!(complete("ba", &creds), None);
    }

    #[test]
    fn regression_completes_never_slices_multibyte_input() {
        assert_eq!(completes("www.example.com", "日本"), None);
        assert_eq!(completes("www.example.com", "wwwé"), None);
        assert_eq!(completes("www.example.com", "ww"), Some("www.example.com"));
    }

    #[test]
    fn completion_only_for_a_bare_host_prefix() {
        let rows = [page("https://github.com/")];
        for input in [
            "",
            "git hub",
            "github.com/",
            "https://git",
            "github.com",
            "gï",
            "x",
        ] {
            assert_eq!(complete(input, &rows), None, "{input}");
        }
        let search = [AddressRow::Search {
            url: "https://github.com/search".into(),
        }];
        assert_eq!(
            complete("git", &search),
            None,
            "only from open or saved pages"
        );
    }
}
