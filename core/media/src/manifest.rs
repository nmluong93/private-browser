use url::Url;

use crate::pieces::resolve;
use crate::{Error, MAX_PIECES, MediaKind, Plan, dash, hls};

/// Largest manifest read. Long videos with exact timelines reach a few MB.
pub const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;

/// Most that a player and a manifest differ about the same video.
const MAX_DIFFERENCE_MS: u64 = 1_000;

/// A picture quality the stream comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    /// Lines of the picture (`1080` for "1080p"), if the stream says so.
    pub height: Option<u32>,
    /// Bits per second, if the stream says so.
    pub bitrate: Option<u64>,
}

/// A stream's manifest, read and checked.
pub struct Manifest(Kind);

enum Kind {
    Hls(hls::Master),
    /// An HLS playlist without a choice of qualities.
    Playlist(Plan),
    Dash(Vec<(Quality, Plan)>),
}

impl Manifest {
    /// Read the manifest at `url` (after redirects). [`MediaKind::File`] is
    /// not a manifest.
    pub fn parse(kind: MediaKind, url: &str, body: &[u8]) -> Result<Self, Error> {
        let base = resolve(&Url::parse(url).map_err(|_| Error::Malformed)?, "")?;
        let text = text(body)?;
        Ok(Self(match kind {
            MediaKind::File => return Err(Error::Unsupported),
            MediaKind::Dash => Kind::Dash(dash::parse(&base, text)?),
            MediaKind::Hls if hls::is_master(text) => Kind::Hls(hls::parse_master(&base, text)?),
            MediaKind::Hls => {
                let list = hls::parse_playlist(&base, text)?;
                Kind::Playlist(hls::plan(vec![list])?)
            }
        }))
    }

    /// Qualities to choose from, best first; at least one.
    pub fn qualities(&self) -> Vec<Quality> {
        match &self.0 {
            Kind::Hls(master) => master.variants.iter().map(|v| v.quality).collect(),
            Kind::Playlist(_) => vec![Quality {
                height: None,
                bitrate: None,
            }],
            Kind::Dash(list) => list.iter().map(|(q, _)| *q).collect(),
        }
    }

    /// Further playlists that [`plan`](Self::plan) needs for a quality.
    pub fn playlists(&self, quality: usize) -> Vec<String> {
        match &self.0 {
            Kind::Hls(master) => master
                .variants
                .get(quality)
                .map_or_else(Vec::new, |v| v.playlists.clone()),
            _ => Vec::new(),
        }
    }

    /// Whether `url` is a playlist of this stream, and so not a video of
    /// its own.
    pub fn lists(&self, url: &str) -> bool {
        match &self.0 {
            Kind::Hls(master) => master.all_playlists.iter().any(|p| p == url),
            _ => false,
        }
    }

    /// What to load for a quality. `playlists` are those named by
    /// [`playlists`](Self::playlists), in that order, each with the URL it
    /// was finally loaded from.
    pub fn plan(&self, quality: usize, playlists: &[(String, Vec<u8>)]) -> Result<Plan, Error> {
        match &self.0 {
            Kind::Playlist(plan) => Ok(plan.clone()),
            Kind::Dash(list) => list
                .get(quality)
                .map(|(_, plan)| plan.clone())
                .ok_or(Error::Malformed),
            Kind::Hls(master) => {
                let variant = master.variants.get(quality).ok_or(Error::Malformed)?;
                if variant.playlists.len() != playlists.len() {
                    return Err(Error::Malformed);
                }
                let lists = playlists
                    .iter()
                    .map(|(url, body)| {
                        let base = resolve(&Url::parse(url).map_err(|_| Error::Malformed)?, "")?;
                        hls::parse_playlist(&base, text(body)?)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let plan = hls::plan(lists)?;
                if plan.tracks.iter().map(Vec::len).sum::<usize>() > MAX_PIECES {
                    return Err(Error::TooLarge);
                }
                Ok(plan)
            }
        }
    }

    /// Whether this is the stream of a player whose video lasts `player_ms`:
    /// tells streams apart on a page that plays several. `playlists` are
    /// those of the first quality, as for [`plan`](Self::plan). `None` when
    /// the stream does not say how long it is, or cannot be planned.
    pub fn lasts(&self, player_ms: u64, playlists: &[(String, Vec<u8>)]) -> Option<bool> {
        let own = self.plan(0, playlists).ok()?.duration_ms?;
        // Players round, and count from the first picture to the last sound.
        Some(own.abs_diff(player_ms) <= MAX_DIFFERENCE_MS)
    }
}

// Holds URLs: never print them.
impl std::fmt::Debug for Manifest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Manifest({} qualities)", self.qualities().len())
    }
}

fn text(body: &[u8]) -> Result<&str, Error> {
    if body.len() > MAX_MANIFEST_BYTES {
        return Err(Error::TooLarge);
    }
    let text = std::str::from_utf8(body).map_err(|_| Error::Malformed)?;
    Ok(text.strip_prefix('\u{FEFF}').unwrap_or(text))
}
