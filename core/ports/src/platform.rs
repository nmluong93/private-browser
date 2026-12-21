use std::path::PathBuf;

/// OS services the core needs: storage paths, connectivity and time.
///
/// Time comes through this port so core logic stays deterministic in tests.
///
/// # Contract
/// - `data_dir` is stable across launches and private to the app.
/// - `now_unix_ms` is monotonic non-decreasing within a process.
pub trait PlatformPort: Send + Sync {
    /// Directory for the app's private data.
    fn data_dir(&self) -> PathBuf;
    /// Whether the device currently has network connectivity.
    fn is_online(&self) -> bool;
    /// Current wall-clock time in milliseconds since the Unix epoch.
    fn now_unix_ms(&self) -> u64;
}
