//! Video downloads (ADR 0031): which responses are videos, and how a
//! streamed video is put together from its HLS or DASH manifest.
//!
//! Pure logic on untrusted input: nothing here loads anything. Sizes and
//! counts are bounded, and video under copy protection (DRM) is refused.

mod dash;
mod error;
mod found;
mod hls;
mod manifest;
mod name;
mod pieces;

pub use error::Error;
pub use found::{MediaKind, classify};
pub use manifest::{MAX_MANIFEST_BYTES, Manifest, Quality};
pub use name::file_stem;
pub use pieces::{ByteRange, Container, MAX_PIECES, Piece, PieceKey, Plan};
