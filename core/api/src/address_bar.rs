//! The address bar's drop-down (ADR 0022): what Enter does, open tabs to
//! switch to, saved pages, and the inline completion, merged and ranked in
//! the core so every shell shows the same rows.

use pb_data::Suggestion;
use pb_ports::TabId;
use pb_privacy::{AddressInput, interpret_input};

use crate::Core;

/// Most "switch to tab" rows, so saved pages still show.
pub const MAX_TAB_ROWS: usize = 3;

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
    /// suggestions for the same input (`DataStore::suggest`), best first.
    ///
    /// Order: what Enter does, then up to [`MAX_TAB_ROWS`] open tabs of
    /// the same mode (never the current one), then saved pages. A saved
    /// page open in a tab becomes a "switch to tab" row; no address is
    /// shown twice. At most `limit` rows. Private and normal tabs never
    /// mix. Per keystroke: no I/O.
    pub fn address_bar_rows(
        &self,
        input: &str,
        private: bool,
        current: Option<TabId>,
        saved: &[Suggestion],
        limit: usize,
    ) -> AddressRows {
        if limit == 0 {
            return AddressRows::default();
        }
        let mut rows = Vec::with_capacity(limit.min(saved.len() + MAX_TAB_ROWS + 1));
        match interpret_input(input, &self.policy) {
            Ok(AddressInput::Url(url)) => rows.push(AddressRow::Go { url }),
            Ok(AddressInput::Search(url)) => rows.push(AddressRow::Search { url }),
            // Nothing to load (empty, or a refused scheme): no Enter row.
            Err(_) => {}
        }
        let state = &self.state;
        let tabs = state.find_tabs(input, Some(private), MAX_TAB_ROWS + 1);
        let mut tab_rows = 0;
        for id in tabs {
            if Some(id) == current || tab_rows == MAX_TAB_ROWS {
                continue;
            }
            if let Some(t) = state.tab(id)
                && let Some(url) = &t.url
                && !shown(&rows, url)
            {
                rows.push(AddressRow::SwitchToTab {
                    tab: id,
                    url: url.clone(),
                    title: t.title.clone(),
                });
                tab_rows += 1;
            }
        }
        for s in saved {
            if rows.len() >= limit {
                break;
            }
            if shown(&rows, &s.url) {
                continue;
            }
            let open = state.tabs().iter().find(|t| {
                t.private == private && Some(t.id) != current && t.url.as_deref() == Some(&s.url)
            });
            rows.push(match open {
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
        rows.truncate(limit);
        let completion = complete(input, &rows);
        AddressRows { rows, completion }
    }
}

fn shown(rows: &[AddressRow], url: &str) -> bool {
    rows.iter().any(|r| r.url() == url)
}

/// The host of a stored, normalised web address, borrowed: after `://`,
/// up to the path, query, fragment or port. `None` for anything else,
/// including IPv6 literals (not worth completing).
fn host_of(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    if rest.starts_with('[') {
        return None;
    }
    let end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    Some(&rest[..end]).filter(|h| !h.is_empty())
}

/// Inline completion of a host prefix, from the rows in order.
fn complete(input: &str, rows: &[AddressRow]) -> Option<String> {
    // Only a bare host prefix: no spaces, paths, schemes or ports.
    if input.is_empty()
        || !input.is_ascii()
        || input
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b"/:?#".contains(&b))
    {
        return None;
    }
    let wants_www = input.len() >= 4 && input[..4].eq_ignore_ascii_case("www.");
    rows.iter()
        .filter(|r| matches!(r, AddressRow::SwitchToTab { .. } | AddressRow::Page { .. }))
        .filter_map(|r| host_of(r.url()))
        .map(|h| {
            if wants_www {
                h
            } else {
                h.strip_prefix("www.").unwrap_or(h)
            }
        })
        .find(|h| {
            h.len() > input.len()
                && h.as_bytes()[..input.len()].eq_ignore_ascii_case(input.as_bytes())
        })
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
        assert_eq!(host_of("http://localhost:8080/"), Some("localhost"));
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
