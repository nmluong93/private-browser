//! HTTP Live Streaming playlists (RFC 8216).

use std::collections::HashMap;

use url::Url;

use crate::pieces::{Pieces, millis, resolve};
use crate::{ByteRange, Container, Error, Piece, PieceKey, Plan, Quality};

/// Most variants and renditions read from one manifest.
const MAX_ENTRIES: usize = 500;

pub(crate) struct Master {
    /// Best first, one per picture height.
    pub(crate) variants: Vec<Variant>,
    /// Every playlist the manifest names.
    pub(crate) all_playlists: Vec<String>,
}

pub(crate) struct Variant {
    pub(crate) quality: Quality,
    /// The picture's playlist, then the sound's if it is separate.
    pub(crate) playlists: Vec<String>,
}

pub(crate) struct Playlist {
    pieces: Vec<Piece>,
    container: Container,
    one_timeline: bool,
    seconds: f64,
}

pub(crate) fn is_master(text: &str) -> bool {
    text.lines().any(|l| l.starts_with("#EXT-X-STREAM-INF:"))
}

/// `NAME=value,NAME="quoted, value"`.
fn attributes(mut rest: &str) -> HashMap<&str, &str> {
    let mut out = HashMap::new();
    while let Some((name, after)) = rest.split_once('=') {
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => {
                let (value, tail) = quoted.split_once('"').unwrap_or((quoted, ""));
                (value, tail.split_once(',').map_or("", |(_, n)| n))
            }
            None => after.split_once(',').unwrap_or((after, "")),
        };
        out.insert(name.trim(), value.trim());
        rest = next;
    }
    out
}

fn check_header(text: &str) -> Result<(), Error> {
    if text.trim_start().starts_with("#EXTM3U") {
        Ok(())
    } else {
        Err(Error::Malformed)
    }
}

/// Only plain AES-128 with a key the page itself loads. Everything else is
/// a DRM system, and stays closed.
fn check_key(attrs: &HashMap<&str, &str>) -> Result<bool, Error> {
    let identity = attrs.get("KEYFORMAT").is_none_or(|f| *f == "identity");
    match attrs.get("METHOD").copied() {
        Some("NONE") => Ok(false),
        Some("AES-128") if identity => Ok(true),
        Some(_) => Err(Error::Protected),
        None => Err(Error::Malformed),
    }
}

pub(crate) fn parse_master(base: &Url, text: &str) -> Result<Master, Error> {
    struct Found<'a> {
        quality: Quality,
        /// Codecs every phone plays, for a choice between equals.
        common: bool,
        audio_only: bool,
        url: String,
        audio: Option<&'a str>,
    }
    check_header(text)?;
    let mut found: Vec<Found> = Vec::new();
    // Group id -> its sound playlist; `None` when it is in the picture's.
    let mut sound: HashMap<&str, (bool, Option<String>)> = HashMap::new();
    let mut all_playlists = Vec::new();
    let mut pending: Option<HashMap<&str, &str>> = None;
    for line in text.lines().map(str::trim) {
        if all_playlists.len() > MAX_ENTRIES {
            return Err(Error::TooLarge);
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(attributes(rest));
        } else if let Some(rest) = line.strip_prefix("#EXT-X-SESSION-KEY:") {
            check_key(&attributes(rest))?;
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let attrs = attributes(rest);
            let url = attrs
                .get("URI")
                .map(|u| resolve(base, u).map(String::from))
                .transpose()?;
            all_playlists.extend(url.clone());
            if attrs.get("TYPE") == Some(&"AUDIO") {
                let group = attrs.get("GROUP-ID").copied().unwrap_or_default();
                let default = attrs.get("DEFAULT") == Some(&"YES");
                let first = !sound.contains_key(group);
                if first || (default && sound.get(group).is_some_and(|(d, _)| !d)) {
                    sound.insert(group, (default, url));
                }
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            let Some(attrs) = pending.take() else {
                continue;
            };
            let url = String::from(resolve(base, line)?);
            all_playlists.push(url.clone());
            let height = attrs
                .get("RESOLUTION")
                .and_then(|r| r.split_once(['x', 'X']))
                .and_then(|(_, h)| h.parse().ok());
            let codecs = attrs.get("CODECS").copied().unwrap_or_default();
            found.push(Found {
                quality: Quality {
                    height,
                    bitrate: attrs.get("BANDWIDTH").and_then(|b| b.parse().ok()),
                },
                common: codecs.is_empty() || codecs.contains("avc1"),
                audio_only: height.is_none()
                    && !codecs.is_empty()
                    && codecs.split(',').all(|c| {
                        ["mp4a", "ac-3", "ec-3", "opus", "fLaC"]
                            .iter()
                            .any(|a| c.trim().starts_with(a))
                    }),
                url,
                audio: attrs.get("AUDIO").copied(),
            });
        }
    }
    if found.iter().any(|f| !f.audio_only) {
        found.retain(|f| !f.audio_only);
    }
    found.sort_by_key(|f| std::cmp::Reverse((f.quality.height, f.common, f.quality.bitrate)));
    // One per height; without heights every bitrate is a choice.
    found.dedup_by(|b, a| match b.quality.height {
        Some(h) => a.quality.height == Some(h),
        None => a.quality == b.quality,
    });
    let variants: Vec<Variant> = found
        .into_iter()
        .map(|f| {
            let separate = f
                .audio
                .and_then(|group| sound.get(group))
                .and_then(|(_, url)| url.clone())
                .filter(|url| *url != f.url);
            Variant {
                quality: f.quality,
                playlists: std::iter::once(f.url).chain(separate).collect(),
            }
        })
        .collect();
    if variants.is_empty() {
        return Err(Error::Malformed);
    }
    Ok(Master {
        variants,
        all_playlists,
    })
}

/// `<length>[@<start>]`; without a start it follows the last range.
fn byte_range(text: &str, next: Option<u64>) -> Result<ByteRange, Error> {
    let (len, start) = match text.trim().split_once('@') {
        Some((len, start)) => (len, start.parse().ok()),
        None => (text.trim(), next),
    };
    let len: u64 = len.parse().map_err(|_| Error::Malformed)?;
    let start = start.ok_or(Error::Malformed)?;
    if len == 0 || start.checked_add(len).is_none() {
        return Err(Error::Malformed);
    }
    Ok(ByteRange { start, len })
}

fn iv(text: &str) -> Result<[u8; 16], Error> {
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .filter(|h| !h.is_empty() && h.len() <= 32)
        .ok_or(Error::Malformed)?;
    u128::from_str_radix(hex, 16)
        .map(u128::to_be_bytes)
        .map_err(|_| Error::Malformed)
}

pub(crate) fn parse_playlist(base: &Url, text: &str) -> Result<Playlist, Error> {
    check_header(text)?;
    let mut pieces = Pieces::default();
    let mut key: Option<(String, Option<[u8; 16]>)> = None;
    let mut sequence: u64 = 0;
    let mut range: Option<&str> = None;
    // Where the last range ended, for the next one without a start.
    let mut last: Option<(String, u64)> = None;
    let mut ended = false;
    let mut container = Container::Ts;
    let mut one_timeline = true;
    let mut segments = 0_u32;
    let mut seconds = 0.0;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sequence = rest.trim().parse().map_err(|_| Error::Malformed)?;
        } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(rest);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            let attrs = attributes(rest);
            key = if check_key(&attrs)? {
                let uri = attrs.get("URI").ok_or(Error::Malformed)?;
                let vector = attrs.get("IV").map(|v| iv(v)).transpose()?;
                Some((resolve(base, uri)?.into(), vector))
            } else {
                None
            };
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            container = Container::Mp4;
            let attrs = attributes(rest);
            let uri = attrs.get("URI").ok_or(Error::Malformed)?;
            pieces.push(Piece {
                url: resolve(base, uri)?.into(),
                range: attrs
                    .get("BYTERANGE")
                    .map(|r| byte_range(r, Some(0)))
                    .transpose()?,
                key: match &key {
                    // The standard asks for an explicit vector here.
                    Some((url, Some(iv))) => Some(PieceKey {
                        url: url.clone(),
                        iv: *iv,
                    }),
                    Some((_, None)) => return Err(Error::Malformed),
                    None => None,
                },
            })?;
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            // Only tells videos apart: a broken one stops no download.
            let length = rest.split(',').next().unwrap_or_default().trim();
            seconds += length.parse::<f64>().unwrap_or_default();
        } else if line == "#EXT-X-DISCONTINUITY" {
            // Before the first piece it changes nothing.
            one_timeline &= segments == 0;
        } else if line == "#EXT-X-ENDLIST" {
            ended = true;
        } else if line == "#EXT-X-I-FRAMES-ONLY" {
            return Err(Error::Unsupported);
        } else if !line.is_empty() && !line.starts_with('#') {
            let url = String::from(resolve(base, line)?);
            let range = match range.take() {
                Some(text) => {
                    let next = last.as_ref().filter(|(u, _)| *u == url).map(|(_, e)| *e);
                    let range = byte_range(text, next)?;
                    last = Some((url.clone(), range.start + range.len));
                    Some(range)
                }
                None => None,
            };
            pieces.push(Piece {
                url,
                range,
                key: key.as_ref().map(|(url, iv)| PieceKey {
                    url: url.clone(),
                    iv: iv.unwrap_or_else(|| u128::from(sequence).to_be_bytes()),
                }),
            })?;
            segments += 1;
            sequence = sequence.saturating_add(1);
        }
    }
    if !ended {
        return Err(Error::Live);
    }
    if segments == 0 {
        return Err(Error::Malformed);
    }
    Ok(Playlist {
        pieces: pieces.finish()?,
        container,
        one_timeline,
        seconds,
    })
}

pub(crate) fn plan(lists: Vec<Playlist>) -> Result<Plan, Error> {
    let container = lists.first().ok_or(Error::Malformed)?.container;
    let one_timeline = lists.iter().all(|l| l.one_timeline);
    // Cut-in parts can only be kept as they came, in one stream.
    if !one_timeline && (lists.len() > 1 || container != Container::Ts) {
        return Err(Error::Unsupported);
    }
    let duration_ms = lists.first().and_then(|l| millis(l.seconds));
    Ok(Plan {
        tracks: lists.into_iter().map(|l| l.pieces).collect(),
        container,
        one_timeline,
        duration_ms,
    })
}
