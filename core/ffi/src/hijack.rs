#![forbid(unsafe_code)]
//! Taps turned against the user, and ads that cover the page (ADR 0034).

use pb_api as api;

use crate::RequestMatcher;

/// The user's last tap on a page, as the content script saw it before the
/// page could react.
#[derive(Clone, uniffi::Record)]
pub struct TapInfo {
    /// Address of the link the user tapped, if it was one.
    pub link: Option<String>,
    /// The user tapped something that closes a window.
    pub closes: bool,
    /// The page already tried to open a tab because of this tap.
    pub opened: bool,
}

impl From<TapInfo> for api::Tap {
    fn from(t: TapInfo) -> Self {
        Self {
            link: t.link,
            closes: t.closes,
            opened: t.opened,
        }
    }
}

// Never print where the user went.
impl std::fmt::Debug for TapInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        api::Tap::from(self.clone()).fmt(f)
    }
}

/// What the content script found in an element that covers part of the page.
#[derive(Clone, uniffi::Record)]
pub struct OverlayInfo {
    /// Letters of visible text, close buttons left out.
    pub letters: u32,
    /// It holds something to use: a field, a button, a video, a frame.
    pub usable: bool,
    /// Pictures and frames in it that were blocked or did not load.
    pub missing: u32,
    /// For each picture it shows, the address it links to, if any.
    pub pictures: Vec<Option<String>>,
    /// Addresses of the links in it.
    pub links: Vec<String>,
    /// It came right after a tap.
    pub after_tap: bool,
    /// An ad window was hidden on this page just before.
    pub after_ad: bool,
}

impl From<OverlayInfo> for api::Overlay {
    fn from(o: OverlayInfo) -> Self {
        Self {
            letters: o.letters,
            usable: o.usable,
            missing: o.missing,
            pictures: o.pictures,
            links: o.links,
            after_tap: o.after_tap,
            after_ad: o.after_ad,
        }
    }
}

impl std::fmt::Debug for OverlayInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        api::Overlay::from(self.clone()).fmt(f)
    }
}

#[uniffi::export]
impl RequestMatcher {
    /// Whether the page at `page_url` may not open `url` in a new tab after
    /// `tap`. Asks no filter list: ask `decide` too.
    pub fn refuses_tab(&self, url: String, page_url: String, tap: TapInfo) -> bool {
        self.shared.refuses_tab(&url, &page_url, &tap.into())
    }

    /// Whether the page at `page_url` may not go to `url` itself after `tap`.
    /// Fast enough for the main thread.
    pub fn refuses_leaving(&self, url: String, page_url: String, tap: TapInfo) -> bool {
        self.shared.refuses_leaving(&url, &page_url, &tap.into())
    }

    /// Whether to hide `overlay`, which covers the page at `page_url`.
    pub fn is_ad_overlay(&self, page_url: String, overlay: OverlayInfo) -> bool {
        self.shared.is_ad_overlay(&page_url, &overlay.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_and_overlays_cross_the_boundary_unchanged() {
        let tap = TapInfo {
            link: Some("https://a.example/".into()),
            closes: true,
            opened: false,
        };
        assert!(!format!("{tap:?}").contains("a.example"));
        assert_eq!(
            api::Tap::from(tap),
            api::Tap {
                link: Some("https://a.example/".into()),
                closes: true,
                opened: false,
            }
        );
        let overlay = OverlayInfo {
            letters: 1,
            usable: true,
            missing: 2,
            pictures: vec![None],
            links: vec!["https://a.example/".into()],
            after_tap: false,
            after_ad: true,
        };
        assert!(!format!("{overlay:?}").contains("a.example"));
        assert_eq!(
            api::Overlay::from(overlay),
            api::Overlay {
                letters: 1,
                usable: true,
                missing: 2,
                pictures: vec![None],
                links: vec!["https://a.example/".into()],
                after_tap: false,
                after_ad: true,
            }
        );
    }
}
