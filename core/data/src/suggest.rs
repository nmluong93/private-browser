//! In-memory index for address-bar suggestions.
//!
//! Built once from the store (in the background, see
//! `DataStore::warm_up`), then kept up to date on every write, so each
//! keystroke is a scan over at most `MAX_HISTORY + MAX_BOOKMARKS`
//! lowercase strings with no I/O and no decryption.

use std::collections::HashMap;

use memchr::memmem::Finder;

use crate::Suggestion;
use crate::crypto::INDEX_LEN;

pub(crate) type Key = [u8; INDEX_LEN];

struct Entry {
    key: Key,
    url: String,
    title: Option<String>,
    /// URL without scheme and `www.`, lowercase: what users type.
    url_key: String,
    title_key: String,
    visits: u32,
    last_visit_ms: u64,
    bookmarked: bool,
    /// The title is the bookmark's, which wins over the page's.
    bookmark_title: bool,
}

/// Suggestions index. Entries sit in one dense vector so a keystroke
/// scans contiguous memory; the map finds an entry by its URL's blind
/// index for writes.
#[derive(Default)]
pub(crate) struct SuggestIndex {
    entries: Vec<Entry>,
    slots: HashMap<Key, usize>,
}

impl SuggestIndex {
    pub(crate) fn upsert(
        &mut self,
        key: Key,
        url: &str,
        title: Option<&str>,
        visits: u32,
        last_visit_ms: u64,
    ) {
        let e = self.entry(key, url);
        if let Some(t) = title.filter(|_| !e.bookmark_title) {
            e.title = Some(t.to_owned());
            e.title_key = t.to_lowercase();
        }
        e.visits = visits;
        e.last_visit_ms = last_visit_ms;
    }

    pub(crate) fn set_bookmarked(&mut self, key: Key, url: &str, title: Option<&str>, on: bool) {
        if on {
            let e = self.entry(key, url);
            e.bookmarked = true;
            if let Some(t) = title {
                e.title = Some(t.to_owned());
                e.title_key = t.to_lowercase();
                e.bookmark_title = true;
            }
        } else if let Some(e) = self.get_mut(&key) {
            e.bookmarked = false;
            e.bookmark_title = false;
            if e.visits == 0 {
                self.remove(&key);
            }
        }
    }

    /// Forget a page's history, keeping it if bookmarked.
    pub(crate) fn remove_history(&mut self, key: &Key) {
        if let Some(e) = self.get_mut(key) {
            e.visits = 0;
            if !e.bookmarked {
                self.remove(key);
            }
        }
    }

    pub(crate) fn clear_history(&mut self) {
        self.entries.retain_mut(|e| {
            e.visits = 0;
            e.bookmarked
        });
        self.slots.clear();
        for (i, e) in self.entries.iter().enumerate() {
            self.slots.insert(e.key, i);
        }
    }

    fn get_mut(&mut self, key: &Key) -> Option<&mut Entry> {
        let i = *self.slots.get(key)?;
        self.entries.get_mut(i)
    }

    fn remove(&mut self, key: &Key) {
        let Some(i) = self.slots.remove(key) else {
            return;
        };
        self.entries.swap_remove(i);
        if let Some(moved) = self.entries.get(i) {
            self.slots.insert(moved.key, i);
        }
    }

    fn entry(&mut self, key: Key, url: &str) -> &mut Entry {
        let i = match self.slots.get(&key) {
            Some(&i) => i,
            None => {
                self.entries.push(Entry {
                    key,
                    url: url.to_owned(),
                    title: None,
                    url_key: url_key(url),
                    title_key: String::new(),
                    visits: 0,
                    last_visit_ms: 0,
                    bookmarked: false,
                    bookmark_title: false,
                });
                let i = self.entries.len() - 1;
                self.slots.insert(key, i);
                i
            }
        };
        &mut self.entries[i]
    }

    /// Best `limit` matches for `input`, best first. `now_ms` ranks recency.
    pub(crate) fn search(&self, input: &str, limit: usize, now_ms: u64) -> Vec<Suggestion> {
        let needle = url_key(input.trim());
        // `limit` may come from the shell unchecked; never reserve more
        // than there are entries.
        let limit = limit.min(self.entries.len());
        if needle.is_empty() || limit == 0 {
            return Vec::new();
        }
        // Keep the top `limit` in a small sorted vector: no full sort.
        let finder = Finder::new(needle.as_bytes());
        let mut best: Vec<(u64, &Entry)> = Vec::with_capacity(limit + 1);
        for e in &self.entries {
            let Some(score) = score(e, &finder, now_ms) else {
                continue;
            };
            if best.len() == limit && best.last().is_some_and(|(s, _)| *s >= score) {
                continue;
            }
            let at = best.partition_point(|(s, _)| *s >= score);
            best.insert(at, (score, e));
            best.truncate(limit);
        }
        best.into_iter()
            .map(|(_, e)| Suggestion {
                url: e.url.clone(),
                title: e.title.clone(),
                bookmarked: e.bookmarked,
            })
            .collect()
    }
}

/// Higher is better; `None` when the entry does not match.
fn score(e: &Entry, finder: &Finder<'_>, now_ms: u64) -> Option<u64> {
    // One SIMD search per field, built once per keystroke.
    let in_url = finder.find(e.url_key.as_bytes());
    let quality: u64 = if in_url == Some(0) {
        3
    } else if starts_a_title_word(&e.title_key, finder) {
        2
    } else if in_url.is_some() || finder.find(e.title_key.as_bytes()).is_some() {
        1
    } else {
        return None;
    };
    let age_days = now_ms.saturating_sub(e.last_visit_ms) / 86_400_000;
    let recency = 30u64.saturating_sub(age_days.min(30));
    let visits = u64::from(e.visits.min(1 << 20));
    let frequency = visits.isqrt();
    let bookmark = u64::from(e.bookmarked);
    // Packed so one comparison ranks by: match quality, then bookmarks,
    // then recent and frequent use, then raw visit count as tie-break.
    Some(quality << 40 | bookmark << 39 | (recency + frequency) << 21 | visits)
}

/// Whether the needle starts a word of the title. A title with the
/// needle only inside words still matches, at the lowest quality.
fn starts_a_title_word(title: &str, finder: &Finder<'_>) -> bool {
    let bytes = title.as_bytes();
    finder.find_iter(bytes).any(|at| {
        title[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
    })
}

/// Lowercase text without a leading scheme or `www.`.
fn url_key(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let lower = rest.to_lowercase();
    match lower.strip_prefix("www.") {
        Some(r) => r.to_owned(),
        None => lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> Key {
        [n; INDEX_LEN]
    }

    fn urls(v: &[Suggestion]) -> Vec<&str> {
        v.iter().map(|s| s.url.as_str()).collect()
    }

    #[test]
    fn host_prefix_matches_beat_title_and_substring_matches() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://news.example/", Some("Daily news"), 1, 0);
        i.upsert(key(2), "https://www.newsletter.test/", None, 1, 0);
        i.upsert(
            key(3),
            "https://blog.test/",
            Some("Newspaper review"),
            50,
            0,
        );
        i.upsert(key(4), "https://other.test/a-news-item", None, 50, 0);
        let got = i.search("news", 10, 0);
        assert_eq!(got.len(), 4);
        assert_eq!(got[3].url, "https://other.test/a-news-item");
        assert_eq!(got[2].url, "https://blog.test/");
        assert!(urls(&got)[..2].contains(&"https://news.example/"));
    }

    #[test]
    fn typing_a_scheme_or_www_still_matches() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://www.example.com/", None, 1, 0);
        for input in ["example", "www.ex", "https://exa", "EXAMPLE.c"] {
            assert_eq!(i.search(input, 5, 0).len(), 1, "{input}");
        }
        assert!(i.search("   ", 5, 0).is_empty());
    }

    #[test]
    fn bookmarks_and_frequent_pages_rank_higher() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://shop.a/", None, 1, 0);
        i.upsert(key(2), "https://shop.b/", None, 400, 0);
        i.set_bookmarked(key(3), "https://shop.c/", Some("Shop C"), true);
        let got = i.search("shop", 3, 0);
        assert_eq!(
            urls(&got),
            ["https://shop.c/", "https://shop.b/", "https://shop.a/"]
        );
        assert!(got[0].bookmarked);
    }

    #[test]
    fn results_are_limited_and_best_first() {
        let mut i = SuggestIndex::default();
        for n in 0..50u8 {
            i.upsert(
                key(n),
                &format!("https://site{n}.test/"),
                None,
                u32::from(n),
                0,
            );
        }
        let got = i.search("site", 3, 0);
        assert_eq!(
            urls(&got),
            [
                "https://site49.test/",
                "https://site48.test/",
                "https://site47.test/"
            ]
        );
    }

    #[test]
    fn removing_from_the_middle_keeps_every_other_entry_reachable() {
        let mut i = SuggestIndex::default();
        for n in 0..10u8 {
            i.upsert(key(n), &format!("https://p{n}.test/"), None, 1, 0);
        }
        i.remove_history(&key(3));
        i.remove_history(&key(0));
        // The entries moved into the freed slots can still be updated.
        i.upsert(key(9), "https://p9.test/", Some("Nine"), 2, 0);
        i.upsert(key(8), "https://p8.test/", Some("Eight"), 2, 0);
        assert_eq!(i.search("test", 20, 0).len(), 8);
        assert_eq!(urls(&i.search("nine", 5, 0)), ["https://p9.test/"]);
        assert!(i.search("p3.", 5, 0).is_empty());
    }

    #[test]
    fn a_title_word_prefix_beats_a_match_inside_a_word() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://x.test/", Some("Mainstream"), 9, 0);
        i.upsert(key(2), "https://y.test/", Some("The stream guide"), 1, 0);
        assert_eq!(
            urls(&i.search("stream", 5, 0)),
            ["https://y.test/", "https://x.test/"]
        );
    }

    #[test]
    fn a_huge_limit_is_capped_to_the_entries() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://a.test/", None, 1, 0);
        assert_eq!(i.search("a", usize::MAX, 0).len(), 1);
    }

    #[test]
    fn a_bookmark_title_wins_and_follows_renames() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://a.test/", Some("Page title"), 1, 0);
        i.set_bookmarked(key(1), "https://a.test/", Some("Mine"), true);
        i.set_bookmarked(key(1), "https://a.test/", Some("Renamed"), true);
        i.upsert(key(1), "https://a.test/", Some("Page title"), 2, 0);
        assert_eq!(i.search("renamed", 5, 0).len(), 1);
        assert!(i.search("page", 5, 0).is_empty());
    }

    #[test]
    fn removing_history_keeps_bookmarks() {
        let mut i = SuggestIndex::default();
        i.upsert(key(1), "https://a.test/", None, 3, 0);
        i.upsert(key(2), "https://b.test/", None, 3, 0);
        i.set_bookmarked(key(2), "https://b.test/", None, true);
        i.clear_history();
        assert_eq!(urls(&i.search("test", 5, 0)), ["https://b.test/"]);
        i.set_bookmarked(key(2), "https://b.test/", None, false);
        assert!(i.search("test", 5, 0).is_empty());
    }
}
