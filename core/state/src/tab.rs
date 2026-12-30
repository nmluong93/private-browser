use pb_ports::{LoadError, TabId};

/// Longest title kept, in characters. Longer titles are cut.
pub const MAX_TITLE_CHARS: usize = 256;

/// One tab as seen by the UI.
#[derive(Clone, PartialEq, Eq)]
pub struct Tab {
    /// Stable id.
    pub id: TabId,
    /// The address to show, if known and displayable: the page's own, one
    /// the user just chose, or the one whose load failed. Never one that a
    /// page still on screen chose (see [`Tab::page_url`]).
    pub url: Option<String>,
    /// Page title, cleaned and bounded by [`sanitize_title`].
    pub title: Option<String>,
    /// Whether the tab uses a non-persistent data store.
    pub private: bool,
    /// Pinned tabs always come first, in their own order, and survive
    /// "close other tabs".
    pub pinned: bool,
    /// A page load is in progress.
    pub loading: bool,
    /// Load progress, 0 to 100.
    pub progress: u8,
    /// A back navigation is possible.
    pub can_go_back: bool,
    /// A forward navigation is possible.
    pub can_go_forward: bool,
    /// Requests blocked by shields since the current page started loading.
    pub blocked_count: u32,
    /// The tab has no engine view (restored or discarded under memory
    /// pressure); it is reloaded from `url` when activated.
    pub discarded: bool,
    /// Why the last page load failed, until the next load starts. The UI
    /// shows an error page for it (see `pb_api::ErrorPage`).
    pub load_error: Option<LoadError>,
    /// The page search in progress, if any (ADR 0025). Memory only.
    pub find: Option<FindInPage>,
    /// The page is playing sound, as the engine reports (ADR 0027).
    pub playing_audio: bool,
    /// The user muted the tab; it stays muted across pages.
    pub muted: bool,
    /// The tab asks for desktop pages ("Request desktop site", ADR 0028).
    pub desktop_mode: bool,
    /// The page on screen and the load behind it.
    pub(crate) address: crate::address::Address,
}

/// Most tabs playing sound that discarding spares (ADR 0027), so pages
/// that report sound cannot keep every tab alive.
pub const MAX_AUDIBLE_SPARED: usize = 4;

impl Tab {
    /// Playing sound the user can hear: muted tabs are not spared.
    pub fn audible(&self) -> bool {
        self.playing_audio && !self.muted
    }
}

/// Longest find-in-page query kept, in characters.
pub const MAX_FIND_QUERY_CHARS: usize = 256;

/// A find-in-page search and what the engine reported for it.
#[derive(Clone, PartialEq, Eq)]
pub struct FindInPage {
    /// What the user is looking for.
    pub query: String,
    /// The highlighted match, from 1; `0` when there is none (yet).
    pub current: u32,
    /// Matches on the page.
    pub total: u32,
}

// The query is what the user typed: never print it.
impl std::fmt::Debug for FindInPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FindInPage({}/{})", self.current, self.total)
    }
}

impl Tab {
    pub(crate) fn new(id: TabId, url: Option<String>, private: bool) -> Self {
        Self {
            id,
            url,
            title: None,
            private,
            pinned: false,
            loading: false,
            progress: 0,
            can_go_back: false,
            can_go_forward: false,
            blocked_count: 0,
            discarded: false,
            load_error: None,
            find: None,
            playing_audio: false,
            muted: false,
            desktop_mode: false,
            address: crate::address::Address::default(),
        }
    }

    /// Forget everything that only the engine view knew.
    pub(crate) fn discard(&mut self) {
        self.discarded = true;
        self.loading = false;
        self.progress = 0;
        self.can_go_back = false;
        self.can_go_forward = false;
        self.load_error = None;
        self.find = None;
        // No view, no sound; the choice to mute stays.
        self.playing_audio = false;
        self.forget_page();
    }

    /// Reset per-page load state when a new load starts.
    pub(crate) fn start_loading(&mut self) {
        self.loading = true;
        self.progress = 0;
        self.blocked_count = 0;
        self.load_error = None;
        // A new page ends the search on the old one.
        self.find = None;
    }
}

// URLs and titles are user data: never print them.
impl std::fmt::Debug for Tab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tab")
            .field("id", &self.id.0)
            .field("has_url", &self.url.is_some())
            .field("private", &self.private)
            .field("pinned", &self.pinned)
            .field("loading", &self.loading)
            .field("discarded", &self.discarded)
            .field("load_error", &self.load_error)
            .field("find", &self.find)
            .field("playing_audio", &self.playing_audio)
            .field("muted", &self.muted)
            .field("desktop_mode", &self.desktop_mode)
            .finish_non_exhaustive()
    }
}

/// Make a page-supplied title safe to show: drop control and
/// text-direction override characters (which can disguise text), collapse
/// whitespace, trim, and cut to [`MAX_TITLE_CHARS`]. Returns `None` when
/// nothing is left.
pub fn sanitize_title(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len().min(MAX_TITLE_CHARS * 4));
    let mut chars = 0;
    let mut pending_space = false;
    for c in raw.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if c.is_control() || is_bidi_control(c) {
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if chars + needed > MAX_TITLE_CHARS {
            break;
        }
        if pending_space {
            out.push(' ');
            chars += 1;
            pending_space = false;
        }
        out.push(c);
        chars += 1;
    }
    (!out.is_empty()).then_some(out)
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_trimmed_and_whitespace_collapsed() {
        assert_eq!(
            sanitize_title("  Hello \n\t  world  ").as_deref(),
            Some("Hello world")
        );
    }

    #[test]
    fn control_and_direction_override_characters_are_removed() {
        assert_eq!(
            sanitize_title("pay\u{202E}lppa\u{0007}.com").as_deref(),
            Some("paylppa.com")
        );
    }

    #[test]
    fn blank_titles_become_none() {
        assert_eq!(sanitize_title(""), None);
        assert_eq!(sanitize_title(" \u{202E}\n "), None);
    }

    #[test]
    fn long_titles_are_cut_to_the_limit() {
        let long = "é".repeat(MAX_TITLE_CHARS * 3);
        let title = sanitize_title(&long).unwrap();
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn debug_output_hides_url_and_title() {
        let mut tab = Tab::new(TabId(1), Some("https://secret.example/".into()), false);
        tab.title = Some("Secret".into());
        let shown = format!("{tab:?}");
        assert!(!shown.contains("ecret"), "{shown}");
    }
}
