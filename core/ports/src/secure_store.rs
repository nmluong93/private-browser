use crate::PortError;

/// Storage for small secrets such as database encryption keys
/// (Keychain on Apple, Android Keystore on Android).
///
/// # Contract
/// - `get` on a missing name returns `Ok(None)`.
/// - `put` overwrites an existing value.
/// - `delete` on a missing name returns `Ok(())`.
pub trait SecureStore: Send + Sync {
    /// Read a secret.
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, PortError>;
    /// Write or replace a secret.
    fn put(&self, name: &str, value: &[u8]) -> Result<(), PortError>;
    /// Remove a secret.
    fn delete(&self, name: &str) -> Result<(), PortError>;
}
