//! Videos found on open pages, and the rules for loading one to save it
//! (ADR 0031). Memory only: the list ends with the page.

use std::collections::HashMap;

use pb_media::{MediaKind, classify, file_stem};
use pb_ports::{EngineEvent, TabId};
use pb_privacy::{PrivacyPolicy, prepare_navigation, site_host, validate_page_url};

use crate::{Core, Error, registrable_domain};

/// Most videos remembered per tab; the oldest goes first.
pub const MAX_VIDEOS_PER_TAB: usize = 30;

/// Most frames remembered per video.
const MAX_FRAMES: usize = 8;

/// What the engine saw a page load.
#[derive(Clone, Copy)]
pub struct MediaReport<'a> {
    /// The tab's page.
    pub page: &'a str,
    /// The page or frame that asked, as the engine names it; maybe empty.
    pub document: &'a str,
    /// What was loaded.
    pub url: &'a str,
    /// The server's `Content-Type`; maybe empty.
    pub content_type: &'a str,
    /// A `<video>` element asked for it.
    pub player: bool,
    /// The engine's number for the page (0) or frame that asked.
    pub frame: i64,
}

/// A `<video>` element on a page, as its frame describes it: untrusted.
#[derive(Clone, Copy)]
pub struct Player<'a> {
    /// The engine's number for the page (0) or frame it is in.
    pub frame: i64,
    /// What it plays, after redirects. A `blob:` address when a script
    /// feeds it, as most players of streams do.
    pub url: &'a str,
}

/// A video the user can save.
#[derive(Clone, PartialEq, Eq)]
pub struct FoundVideo {
    /// Its address: a file or a manifest.
    pub url: String,
    /// How it is delivered.
    pub kind: MediaKind,
    /// A safe file name without extension. Empty for a private tab: the file
    /// outlives it where other apps look, so its name must not tell the
    /// page. The shell then uses a word of its own, such as "Video".
    pub name: String,
    /// The rules for loading it.
    pub access: VideoAccess,
}

/// How to load a video and its pieces: as little about the user as the
/// page itself would have told. Independent of the tab, which may close.
#[derive(Clone, PartialEq, Eq)]
pub struct VideoAccess {
    /// Load with the private tabs' storage.
    pub private: bool,
    /// The site that gets its cookies, if any does.
    site: Option<String>,
    secure: bool,
    referrer: Option<String>,
}

/// One request of a download, ready for the engine's network stack.
#[derive(Clone, PartialEq, Eq)]
pub struct VideoRequest {
    /// What to load.
    pub url: String,
    /// Send cookies. Only to the page's own site: the engine treats a
    /// download as a visit, and would hand other sites their own cookies.
    /// Never for what a frame of another site asked for: it could name any
    /// address of the page's site.
    pub cookies: bool,
    /// Origin of the page or frame that played it.
    pub referrer: Option<String>,
}

impl VideoAccess {
    /// Prepare one request. Ask again for every redirect, so that it cannot
    /// carry cookies to another site or leave HTTPS.
    pub fn request(&self, url: &str) -> Result<VideoRequest, Error> {
        let rules = PrivacyPolicy {
            // As browsers do for media in a secure page.
            https_only: self.secure,
            // Signed addresses break when they are changed.
            strip_tracking_params: false,
            ..PrivacyPolicy::default()
        };
        let url = prepare_navigation(url, &rules)?;
        let host = site_host(&url).ok_or(pb_privacy::Error::InvalidUrl)?;
        let referrer = self
            .referrer
            .clone()
            .filter(|r| url.starts_with("https:") || !r.starts_with("https:"));
        Ok(VideoRequest {
            cookies: self.site.as_deref() == Some(&registrable_domain(&host)),
            referrer,
            url,
        })
    }
}

#[derive(Clone)]
struct Seen {
    url: String,
    kind: MediaKind,
    page_host: String,
    referrer: Option<String>,
    /// The page itself asked, or a frame of its site.
    own: bool,
    /// Every frame that loaded it.
    frames: Vec<i64>,
}

/// Found videos per tab. Tabs without any have no entry.
#[derive(Default)]
pub(crate) struct Videos(HashMap<TabId, Vec<Seen>>);

impl Videos {
    pub(crate) fn on_event(&mut self, event: &EngineEvent) {
        if let EngineEvent::LoadStarted(tab) = event {
            self.0.remove(tab);
        }
    }

    pub(crate) fn prune(&mut self, state: &pb_state::BrowserState) {
        if !self.0.is_empty() {
            self.0
                .retain(|id, _| state.tab(*id).is_some_and(|t| !t.discarded));
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0 = HashMap::new();
    }
}

/// The address of a file on the web. A part after `#`, such as the second to
/// start at, is not sent to the server and makes no other video.
fn file_url(url: &str) -> Option<String> {
    validate_page_url(url.split('#').next()?)
}

/// `scheme://host[:port]/` of a web address.
fn origin(url: &str) -> Option<String> {
    let url = validate_page_url(url)?;
    let start = url.find("://")? + 3;
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i);
    // A name and password in the address are nobody else's business.
    let host = url[start..end].rsplit('@').next()?;
    Some(format!("{}{host}/", &url[..start]))
}

impl Core {
    /// The host of the page on screen in `tab`.
    fn shown_host(&self, tab: TabId) -> Option<String> {
        let tab = self.state.tab(tab).filter(|t| !t.discarded)?;
        site_host(tab.page_url().flatten()?)
    }

    /// The engine loaded something that may be a video. Reports are
    /// untrusted, and those of a page no longer on screen are dropped.
    /// Returns whether the tab has a new video. Cheap: no request is made.
    pub fn note_media(&mut self, tab: TabId, report: MediaReport<'_>) -> bool {
        let Some(kind) = classify(report.url, report.content_type, report.player) else {
            return false;
        };
        let (Some(url), Some(page_host)) = (file_url(report.url), site_host(report.page)) else {
            return false;
        };
        if self.shown_host(tab).as_deref() != Some(&page_host) {
            return false;
        }
        let own = site_host(report.document)
            .is_some_and(|d| registrable_domain(&d) == registrable_domain(&page_host));
        let list = self.videos.0.entry(tab).or_default();
        if let Some(known) = list.iter_mut().find(|v| v.url == url) {
            if known.frames.len() < MAX_FRAMES && !known.frames.contains(&report.frame) {
                known.frames.push(report.frame);
            }
            return false;
        }
        if list.len() == MAX_VIDEOS_PER_TAB {
            list.remove(0);
        }
        list.push(Seen {
            url,
            kind,
            page_host,
            own,
            frames: vec![report.frame],
            referrer: origin(report.document).or_else(|| origin(report.page)),
        });
        true
    }

    /// Videos found on the page `tab` shows, newest first. Streams may be
    /// listed more than once, as their manifest and as its playlists: once
    /// the manifests are read, drop those that
    /// [`Manifest::lists`](pb_media::Manifest::lists).
    pub fn videos(&self, tab: TabId) -> Vec<FoundVideo> {
        self.listed(tab, |_| true)
    }

    /// The videos `player` on the page of `tab` may be showing, newest
    /// first: the one it names, or, when a script feeds it, the streams its
    /// frame loaded. None: there is nothing to save, so offer nothing.
    /// A stream found this way may still be another player's: ask
    /// [`Manifest::lasts`](pb_media::Manifest::lasts) before saving it.
    pub fn videos_of(&self, tab: TabId, player: Player<'_>) -> Vec<FoundVideo> {
        if player.url.starts_with("blob:") {
            return self.listed(tab, |v| {
                v.frames.contains(&player.frame) && v.kind != MediaKind::File
            });
        }
        let Some(url) = file_url(player.url) else {
            return Vec::new();
        };
        self.listed(tab, |v| v.url == url)
    }

    fn listed(&self, tab: TabId, wanted: impl Fn(&Seen) -> bool) -> Vec<FoundVideo> {
        let (Some(list), Some(host), Some(t)) = (
            self.videos.0.get(&tab),
            self.shown_host(tab),
            self.state.tab(tab),
        ) else {
            return Vec::new();
        };
        let secure = t
            .page_url()
            .flatten()
            .is_some_and(|u| u.starts_with("https:"));
        let name = if t.private {
            String::new()
        } else {
            t.title
                .as_deref()
                .and_then(file_stem)
                .or_else(|| file_stem(&host))
                .unwrap_or_default()
        };
        list.iter()
            .rev()
            // A page can move on without a load.
            .filter(|v| v.page_host == host && wanted(v))
            .map(|v| FoundVideo {
                url: v.url.clone(),
                kind: v.kind,
                name: name.clone(),
                access: VideoAccess {
                    private: t.private,
                    site: v.own.then(|| registrable_domain(&host)),
                    secure,
                    referrer: v.referrer.clone(),
                },
            })
            .collect()
    }
}

// Addresses and names are user data: never print them.
impl std::fmt::Debug for FoundVideo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FoundVideo({:?})", self.kind)
    }
}

impl std::fmt::Debug for VideoAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VideoAccess(private: {})", self.private)
    }
}

impl std::fmt::Debug for VideoRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VideoRequest(cookies: {})", self.cookies)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_has_no_path_and_no_password() {
        assert_eq!(
            origin("https://me:pw@a.test:81/x?y").as_deref(),
            Some("https://a.test:81/")
        );
        assert_eq!(origin("about:blank"), None);
    }
}
