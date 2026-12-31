use url::Url;

use crate::Error;

/// Most pieces in one download, over all tracks: about 22 hours of
/// four-second pieces.
pub const MAX_PIECES: usize = 20_000;
/// Longest piece URL. Signed addresses are long, but not this long.
pub(crate) const MAX_URL_BYTES: usize = 8 * 1024;
/// Most URL text in one plan.
pub(crate) const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// Part of a file on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// First byte.
    pub start: u64,
    /// Number of bytes, never zero.
    pub len: u64,
}

/// How a piece is encrypted: AES-128 in CBC mode with a key any viewer of
/// the page can load (HLS `METHOD=AES-128`). This is not DRM.
#[derive(Clone, PartialEq, Eq)]
pub struct PieceKey {
    /// Where the 16-byte key is.
    pub url: String,
    /// Initialization vector.
    pub iv: [u8; 16],
}

/// One request of a download. A track is its pieces, one after another.
#[derive(Clone, PartialEq, Eq)]
pub struct Piece {
    /// Absolute `http(s)` URL.
    pub url: String,
    /// Only this part of it.
    pub range: Option<ByteRange>,
    /// Decrypt it with this.
    pub key: Option<PieceKey>,
}

// URLs are user data: never print them.
impl std::fmt::Debug for PieceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PieceKey")
    }
}

impl std::fmt::Debug for Piece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Piece(range: {:?}, encrypted: {})",
            self.range,
            self.key.is_some()
        )
    }
}

/// File format the pieces of a video track add up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// (Fragmented) MP4.
    Mp4,
    /// WebM.
    WebM,
    /// MPEG transport stream.
    Ts,
}

/// How to download one quality of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The video track (with sound, if it is the only one), then a
    /// separate sound track.
    pub tracks: Vec<Vec<Piece>>,
    /// Format of the video track.
    pub container: Container,
    /// The pieces share one clock, so they can be repacked into one MP4 or
    /// WebM file. Without it (a stream with ads cut in) only a transport
    /// stream still plays as it is.
    pub one_timeline: bool,
    /// How long the video plays, as the manifest says.
    pub duration_ms: Option<u64>,
}

/// `seconds` from a manifest, if it is a length a video can have.
pub(crate) fn millis(seconds: f64) -> Option<u64> {
    std::time::Duration::try_from_secs_f64(seconds)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .filter(|ms| *ms > 0)
}

/// Collects pieces within the limits.
#[derive(Default)]
pub(crate) struct Pieces {
    list: Vec<Piece>,
    text: usize,
}

impl Pieces {
    pub(crate) fn push(&mut self, piece: Piece) -> Result<(), Error> {
        self.text += piece.url.len() + piece.key.as_ref().map_or(0, |k| k.url.len());
        if self.list.len() >= MAX_PIECES || self.text > MAX_TEXT_BYTES {
            return Err(Error::TooLarge);
        }
        self.list.push(piece);
        Ok(())
    }

    /// Bytes of URL text so far.
    pub(crate) fn text(&self) -> usize {
        self.text
    }

    pub(crate) fn finish(self) -> Result<Vec<Piece>, Error> {
        if self.list.is_empty() {
            return Err(Error::Malformed);
        }
        Ok(self.list)
    }
}

/// `reference` as the manifest at `base` means it: `http(s)` only.
pub(crate) fn resolve(base: &Url, reference: &str) -> Result<Url, Error> {
    if reference.len() > MAX_URL_BYTES {
        return Err(Error::TooLarge);
    }
    let url = base.join(reference.trim()).map_err(|_| Error::Malformed)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(Error::Unsupported);
    }
    if url.as_str().len() > MAX_URL_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(url)
}
