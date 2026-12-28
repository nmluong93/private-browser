use std::path::PathBuf;

use crate::PortError;

/// OS services the core needs: storage paths, connectivity, time and
/// secure randomness.
///
/// Time comes through this port so core logic stays deterministic in tests.
///
/// # Contract
/// - `data_dir` is stable across launches and private to the app.
/// - `now_unix_ms` is monotonic non-decreasing within a process.
/// - `fill_random` fills the whole buffer from the OS's cryptographically
///   secure generator (`SecRandomCopyBytes`, `SecureRandom`, ...), or fails;
///   it never returns predictable bytes.
pub trait PlatformPort: Send + Sync {
    /// Directory for the app's private data.
    fn data_dir(&self) -> PathBuf;
    /// Whether the device currently has network connectivity.
    fn is_online(&self) -> bool;
    /// Current wall-clock time in milliseconds since the Unix epoch.
    fn now_unix_ms(&self) -> u64;
    /// Fill `buf` with cryptographically secure random bytes.
    fn fill_random(&self, buf: &mut [u8]) -> Result<(), PortError>;
}
