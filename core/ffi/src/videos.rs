#![forbid(unsafe_code)]
//! Video downloads (ADR 0031). The core finds videos, reads manifests and
//! says how to load each piece; the shell loads and saves them.

use std::sync::Arc;

use pb_api::{self as api, MediaError, MediaReport, TabId};

use crate::{BrowserCore, BrowserError};

/// How a video is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MediaKindInfo {
    /// One file: load it as it is.
    File,
    /// A stream: read its manifest first.
    Stream,
}

/// Why a video cannot be downloaded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum VideoError {
    /// Under copy protection (DRM), which the browser never bypasses.
    #[error("video is protected")]
    Protected,
    /// Still being broadcast.
    #[error("video is live")]
    Live,
    /// The stream is broken, too long, or of a kind the core cannot read.
    #[error("stream is not supported")]
    Unsupported,
}

impl From<MediaError> for VideoError {
    fn from(e: MediaError) -> Self {
        match e {
            MediaError::Protected => Self::Protected,
            MediaError::Live => Self::Live,
            MediaError::Malformed | MediaError::TooLarge | MediaError::Unsupported => {
                Self::Unsupported
            }
        }
    }
}

/// One request of a download. Load it without following redirects: ask
/// [`FoundVideo::request`] about each.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct VideoRequestInfo {
    /// What to load.
    pub url: String,
    /// Send the site's cookies; never without this.
    pub cookies: bool,
    /// `Referer` header.
    pub referrer: Option<String>,
}

/// A picture quality to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct QualityInfo {
    /// Lines of the picture (`1080` for "1080p").
    pub height: Option<u32>,
    /// Bits per second.
    pub bitrate: Option<u64>,
}

/// A playlist the shell loaded.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlaylistBody {
    /// Where it was finally loaded from.
    pub url: String,
    /// Its content.
    pub body: Vec<u8>,
}

/// One piece of a track.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PieceInfo {
    /// What to load.
    pub url: String,
    /// First byte, if only a part of it is meant.
    pub start: Option<u64>,
    /// Number of bytes of that part.
    pub length: Option<u64>,
    /// Decrypt with the 16-byte key at this address (AES-128, CBC, PKCS#7).
    pub key_url: Option<String>,
    /// The 16-byte vector for it.
    pub iv: Option<Vec<u8>>,
}

/// File format of a downloaded video track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ContainerKind {
    /// (Fragmented) MP4.
    Mp4,
    /// WebM.
    WebM,
    /// MPEG transport stream.
    Ts,
}

/// How to download a stream.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlanInfo {
    /// Picture, then sound if it is separate. Write the pieces of a track
    /// into one file, in order.
    pub tracks: Vec<Vec<PieceInfo>>,
    /// Format of the first track.
    pub container: ContainerKind,
    /// Repack the tracks into one ordinary file. Otherwise keep the only
    /// track as it is.
    pub one_timeline: bool,
}

// Addresses are user data: never print them.
macro_rules! silent_debug {
    ($($t:ident),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        }
    )*};
}
silent_debug!(VideoRequestInfo, PlaylistBody, PieceInfo, PlanInfo);

/// A video on an open page. Stays usable after the tab closed.
#[derive(uniffi::Object)]
pub struct FoundVideo {
    inner: api::FoundVideo,
}

#[uniffi::export]
impl FoundVideo {
    /// Its address, for [`request`](Self::request). Do not show or log it.
    pub fn url(&self) -> String {
        self.inner.url.clone()
    }

    /// How it is delivered.
    pub fn kind(&self) -> MediaKindInfo {
        match self.inner.kind {
            api::MediaKind::File => MediaKindInfo::File,
            api::MediaKind::Hls | api::MediaKind::Dash => MediaKindInfo::Stream,
        }
    }

    /// A safe file name, without extension. Empty for a private tab: use a
    /// word that tells nothing about the page.
    pub fn name(&self) -> String {
        self.inner.name.clone()
    }

    /// The host it comes from, to tell videos apart.
    pub fn host(&self) -> String {
        api::display_host(&self.inner.url).unwrap_or_default()
    }

    /// Load everything about it in private mode.
    pub fn private(&self) -> bool {
        self.inner.access.private
    }

    /// The rules for loading `url`: the video itself, a piece, a key, or
    /// where one of them redirects to.
    pub fn request(&self, url: String) -> Result<VideoRequestInfo, BrowserError> {
        let r = self.inner.access.request(&url)?;
        Ok(VideoRequestInfo {
            url: r.url,
            cookies: r.cookies,
            referrer: r.referrer,
        })
    }

    /// Read the stream's manifest, loaded from `url` after redirects. Up
    /// to [`max_manifest_bytes`]; parses, so call it off the UI thread.
    pub fn read_manifest(
        &self,
        url: String,
        body: Vec<u8>,
    ) -> Result<Arc<VideoManifest>, VideoError> {
        let inner = api::Manifest::parse(self.inner.kind, &url, &body)?;
        Ok(Arc::new(VideoManifest { inner }))
    }
}

/// A stream's manifest.
#[derive(uniffi::Object)]
pub struct VideoManifest {
    inner: api::Manifest,
}

#[uniffi::export]
impl VideoManifest {
    /// Qualities, best first; at least one.
    pub fn qualities(&self) -> Vec<QualityInfo> {
        self.inner
            .qualities()
            .into_iter()
            .map(|q| QualityInfo {
                height: q.height,
                bitrate: q.bitrate,
            })
            .collect()
    }

    /// Playlists to load for a quality (its position in the list).
    pub fn playlists(&self, quality: u32) -> Vec<String> {
        self.inner.playlists(index(quality))
    }

    /// Whether `video` is only a part of this stream: do not list it.
    pub fn lists(&self, video: Arc<FoundVideo>) -> bool {
        self.inner.lists(&video.inner.url)
    }

    /// Whether a player with a video of `player_ms` shows this one; nothing
    /// when the stream does not tell. `playlists` are those of the first quality, in their order.
    /// Parses, so call it off the UI thread.
    pub fn lasts(&self, player_ms: u64, playlists: Vec<PlaylistBody>) -> Option<bool> {
        self.inner.lasts(player_ms, &bodies(playlists))
    }

    /// What to load for a quality, given its playlists in their order.
    pub fn plan(&self, quality: u32, playlists: Vec<PlaylistBody>) -> Result<PlanInfo, VideoError> {
        let plan = self.inner.plan(index(quality), &bodies(playlists))?;
        Ok(PlanInfo {
            tracks: plan
                .tracks
                .into_iter()
                .map(|t| t.into_iter().map(Into::into).collect())
                .collect(),
            container: match plan.container {
                api::Container::Mp4 => ContainerKind::Mp4,
                api::Container::WebM => ContainerKind::WebM,
                api::Container::Ts => ContainerKind::Ts,
            },
            one_timeline: plan.one_timeline,
        })
    }
}

fn bodies(playlists: Vec<PlaylistBody>) -> Vec<(String, Vec<u8>)> {
    playlists.into_iter().map(|p| (p.url, p.body)).collect()
}

fn index(quality: u32) -> usize {
    usize::try_from(quality).unwrap_or(usize::MAX)
}

impl From<api::Piece> for PieceInfo {
    fn from(p: api::Piece) -> Self {
        let (key_url, iv) = p.key.map(|k| (k.url, k.iv.to_vec())).unzip();
        Self {
            url: p.url,
            start: p.range.map(|r| r.start),
            length: p.range.map(|r| r.len),
            key_url,
            iv,
        }
    }
}

/// The largest manifest or playlist to load; stop reading after that.
#[uniffi::export]
pub fn max_manifest_bytes() -> u64 {
    u64::try_from(api::MAX_MANIFEST_BYTES).unwrap_or(u64::MAX)
}

#[uniffi::export]
impl BrowserCore {
    /// The engine loaded something that may be a video: `page` is the
    /// tab's page, `document` the page or frame that asked, `player` says
    /// that a `<video>` element did, `frame` is the engine's number for the
    /// page (0) or frame. Returns whether a video was found.
    // One call from Kotlin and Swift; a record would only move the names.
    #[allow(clippy::too_many_arguments)]
    pub fn note_media(
        &self,
        tab: u64,
        page: String,
        document: String,
        url: String,
        content_type: String,
        player: bool,
        frame: i64,
    ) -> bool {
        self.lock().note_media(
            TabId(tab),
            MediaReport {
                page: &page,
                document: &document,
                url: &url,
                content_type: &content_type,
                player,
                frame,
            },
        )
    }

    /// The videos that a `<video>` element may be showing: `frame` is where
    /// it is, `url` what it plays. Empty: offer no download for it. With
    /// several, [`VideoManifest::lasts`] tells which.
    pub fn videos_of(&self, tab: u64, frame: i64, url: String) -> Vec<Arc<FoundVideo>> {
        self.lock()
            .videos_of(TabId(tab), api::Player { frame, url: &url })
            .into_iter()
            .map(|inner| Arc::new(FoundVideo { inner }))
            .collect()
    }

    /// Videos on the page the tab shows, newest first.
    pub fn videos(&self, tab: u64) -> Vec<Arc<FoundVideo>> {
        self.lock()
            .videos(TabId(tab))
            .into_iter()
            .map(|inner| Arc::new(FoundVideo { inner }))
            .collect()
    }
}
