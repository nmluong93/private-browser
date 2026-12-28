//! Finding open tabs by what the user types: the tab switcher's search
//! field and the address bar's "switch to tab" rows.

use pb_ports::TabId;

use super::BrowserState;

/// Longest query looked at, in bytes. Longer input matches nothing.
pub const MAX_TAB_QUERY_BYTES: usize = 256;

impl BrowserState {
    /// Tabs whose title or address contains `query`, in display order, at
    /// most `limit`. Case is ignored (fully for ASCII, by Unicode lower
    /// case otherwise). An empty or over-long query matches nothing.
    /// Addresses are matched as stored (punycode hosts, percent-encoded
    /// paths), so non-ASCII input finds a tab by its title only.
    ///
    /// `private` keeps only private (`Some(true)`) or normal
    /// (`Some(false)`) tabs, so a private window never suggests the
    /// user's normal tabs and the reverse. `None` searches both.
    ///
    /// No allocation per tab for ASCII queries: this runs per keystroke.
    pub fn find_tabs(&self, query: &str, private: Option<bool>, limit: usize) -> Vec<TabId> {
        let query = query.trim();
        if query.is_empty() || query.len() > MAX_TAB_QUERY_BYTES || limit == 0 {
            return Vec::new();
        }
        let needle = Needle::new(query);
        self.tabs
            .iter()
            .filter(|t| private.is_none_or(|p| t.private == p))
            .filter(|t| {
                t.title.as_deref().is_some_and(|s| needle.found_in(s))
                    || t.url.as_deref().is_some_and(|s| needle.found_in(s))
            })
            .map(|t| t.id)
            .take(limit)
            .collect()
    }
}

enum Needle<'a> {
    Ascii(&'a [u8]),
    /// Lower-cased once per search.
    Unicode(Vec<char>),
}

impl<'a> Needle<'a> {
    fn new(query: &'a str) -> Self {
        if query.is_ascii() {
            Self::Ascii(query.as_bytes())
        } else {
            Self::Unicode(query.chars().flat_map(char::to_lowercase).collect())
        }
    }

    fn found_in(&self, hay: &str) -> bool {
        match self {
            Self::Ascii(n) => hay
                .as_bytes()
                .windows(n.len())
                .any(|w| w.eq_ignore_ascii_case(n)),
            // Compared lazily from each start: no copy of the hay.
            Self::Unicode(n) => hay.char_indices().any(|(i, _)| {
                let mut lower = hay[i..].chars().flat_map(char::to_lowercase);
                n.iter().all(|c| lower.next() == Some(*c))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Needle;

    #[test]
    fn ascii_search_ignores_case_and_handles_short_hay() {
        let n = Needle::new("GitHub");
        assert!(n.found_in("https://github.com/x"));
        assert!(!n.found_in("git"));
        assert!(!n.found_in(""));
    }

    #[test]
    fn unicode_search_ignores_case() {
        assert!(Needle::new("ÉCOLE").found_in("Une école"));
        assert!(Needle::new("bücher").found_in("BÜCHER kaufen"));
        assert!(!Needle::new("bücher").found_in("Bucher"));
    }
}
