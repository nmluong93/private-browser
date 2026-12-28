//! Fingerprinting protection: per-site, per-session noise seeds.
//!
//! Sites fingerprint a browser by reading values that differ slightly per
//! device (canvas and audio rendering, WebGL, CPU count). The shell's
//! document-start script adds small noise to those values, from a seed
//! the core derives here. The seed differs per site, so two sites cannot
//! link a visitor by comparing values, and per session, so one site cannot
//! recognize a returning visitor. A site sees the same values on every page
//! within a session, so it does not break (ADR 0009).
//!
//! Seeds come from two independent 32-byte session keys held only in
//! memory, one for normal and one for private tabs, so a site cannot link
//! the two. Each key is replaced only from itself, by a one-way step:
//! [`FingerprintKeys::rotate`] replaces both (Burn) and
//! [`FingerprintKeys::rotate_private`] the private one (when the last
//! private tab closes). Neither current key can recompute an earlier one.

use std::fmt;

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

/// Bytes of random input [`FingerprintKeys::from_random`] needs: one
/// independent 32-byte key each for normal and private tabs.
pub const FINGERPRINT_KEY_BYTES: usize = 64;

const ROTATE_LABEL: &[u8] = b"pb-privacy/fingerprint/rotate/v1";
const SITE_LABEL: &[u8] = b"pb-privacy/fingerprint/site/v1\0";

/// CPU counts reported to pages. Common values, so the reported one says
/// little about the device.
const CPU_COUNTS: [u8; 2] = [4, 8];
/// Device memory (GiB) reported to pages, where the engine exposes it.
/// Browsers round this down and cap it at 8.
const DEVICE_MEMORY_GB: u8 = 8;

/// The session's fingerprinting keys. Memory only; never stored.
pub struct FingerprintKeys {
    normal: Zeroizing<[u8; 32]>,
    private: Zeroizing<[u8; 32]>,
}

impl FingerprintKeys {
    /// Keys from fresh random bytes (from the platform's secure random
    /// source).
    pub fn from_random(random: [u8; FINGERPRINT_KEY_BYTES]) -> Self {
        let random = Zeroizing::new(random);
        let mut normal = Zeroizing::new([0u8; 32]);
        let mut private = Zeroizing::new([0u8; 32]);
        normal.copy_from_slice(&random[..32]);
        private.copy_from_slice(&random[32..]);
        Self { normal, private }
    }

    /// Replace both keys. Seeds made after this cannot be linked to those
    /// made before: the old keys cannot be computed from the new ones.
    pub fn rotate(&mut self) {
        self.normal = derive(&self.normal, ROTATE_LABEL);
        self.rotate_private();
    }

    /// Replace the private-tab key only.
    pub fn rotate_private(&mut self) {
        self.private = derive(&self.private, ROTATE_LABEL);
    }

    /// The plan for pages of `site` (from [`site_host`](crate::site_host))
    /// in a normal or private tab.
    pub fn plan(&self, site: &str, private: bool) -> FingerprintPlan {
        let key = if private { &self.private } else { &self.normal };
        let mut mac = keyed(key);
        mac.update(SITE_LABEL);
        mac.update(site.as_bytes());
        let seed: [u8; 32] = mac.finalize().into_bytes().into();
        let cpu = CPU_COUNTS[usize::from(seed[0] & 1)];
        FingerprintPlan {
            seed,
            hardware_concurrency: cpu,
            device_memory_gb: DEVICE_MEMORY_GB,
        }
    }
}

// Keys must never reach logs.
impl fmt::Debug for FingerprintKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FingerprintKeys(..)")
    }
}

/// What the shell's document-start script needs for one page.
#[derive(Clone, PartialEq, Eq)]
pub struct FingerprintPlan {
    /// Seeds the noise added to canvas, audio and WebGL reads. The same
    /// for every page of a site within a session.
    pub seed: [u8; 32],
    /// `navigator.hardwareConcurrency` to report.
    pub hardware_concurrency: u8,
    /// `navigator.deviceMemory` to report, where the engine has it.
    pub device_memory_gb: u8,
}

// The seed identifies the session to the site; keep it out of logs.
impl fmt::Debug for FingerprintPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FingerprintPlan")
            .field("hardware_concurrency", &self.hardware_concurrency)
            .field("device_memory_gb", &self.device_memory_gb)
            .finish_non_exhaustive()
    }
}

fn keyed(key: &[u8; 32]) -> HmacSha256 {
    // HMAC zero-pads a short key to the hash's 64-byte block, so passing
    // the padded block gives the same MAC with no fallible length check.
    let mut block = Zeroizing::new([0u8; 64]);
    block[..32].copy_from_slice(key);
    <HmacSha256 as KeyInit>::new(&(*block).into())
}

fn derive(key: &[u8; 32], label: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut mac = keyed(key);
    mac.update(label);
    Zeroizing::new(mac.finalize().into_bytes().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(b: u8) -> FingerprintKeys {
        let mut r = [b; 64];
        r[32..].fill(b.wrapping_add(0x55));
        FingerprintKeys::from_random(r)
    }

    #[test]
    fn regression_the_normal_key_cannot_recompute_a_private_key() {
        // Two sessions with the same normal key but different private
        // halves: the private seeds must differ, so they cannot come from
        // the normal key.
        let mut a = [1u8; 64];
        let mut b = [1u8; 64];
        a[32..].fill(2);
        b[32..].fill(3);
        let (a, b) = (
            FingerprintKeys::from_random(a),
            FingerprintKeys::from_random(b),
        );
        assert_eq!(a.plan("x.example", false), b.plan("x.example", false));
        assert_ne!(
            a.plan("x.example", true).seed,
            b.plan("x.example", true).seed
        );
    }

    #[test]
    fn a_site_gets_the_same_plan_on_every_page_of_a_session() {
        let k = keys(1);
        assert_eq!(k.plan("news.example", false), k.plan("news.example", false));
    }

    #[test]
    fn different_sites_get_unrelated_seeds() {
        let k = keys(1);
        assert_ne!(
            k.plan("a.example", false).seed,
            k.plan("b.example", false).seed
        );
    }

    #[test]
    fn private_tabs_cannot_be_linked_to_normal_tabs() {
        let k = keys(1);
        assert_ne!(
            k.plan("a.example", false).seed,
            k.plan("a.example", true).seed
        );
    }

    #[test]
    fn a_new_session_gets_new_seeds() {
        assert_ne!(
            keys(1).plan("a.example", false).seed,
            keys(2).plan("a.example", false).seed
        );
    }

    #[test]
    fn rotating_changes_every_seed_and_never_repeats_the_old_keys() {
        let mut k = keys(1);
        let before = (k.plan("a.example", false), k.plan("a.example", true));
        k.rotate();
        let after = (k.plan("a.example", false), k.plan("a.example", true));
        assert_ne!(before.0.seed, after.0.seed);
        assert_ne!(before.1.seed, after.1.seed);
        // The new normal key is not the old private one, and vice versa.
        assert_ne!(after.0.seed, before.1.seed);
        assert_ne!(after.1.seed, before.0.seed);
    }

    #[test]
    fn rotating_the_private_key_leaves_normal_tabs_alone() {
        let mut k = keys(1);
        let normal = k.plan("a.example", false);
        let private = k.plan("a.example", true);
        k.rotate_private();
        assert_eq!(k.plan("a.example", false), normal);
        assert_ne!(k.plan("a.example", true).seed, private.seed);
    }

    #[test]
    fn reported_values_are_common_ones() {
        let k = keys(3);
        for site in ["a.example", "b.example", "c.example", "d.example"] {
            let p = k.plan(site, false);
            assert!(CPU_COUNTS.contains(&p.hardware_concurrency));
            assert_eq!(p.device_memory_gb, 8);
        }
    }

    #[test]
    fn padded_key_gives_standard_hmac() {
        // RFC 4231 test case 2 uses a short key; check our padding against
        // the variable-length constructor on a 32-byte key instead.
        let key = [7u8; 32];
        let mut a = keyed(&key);
        a.update(b"x");
        let mut b = <HmacSha256 as Mac>::new_from_slice(&key).unwrap();
        b.update(b"x");
        assert_eq!(a.finalize().into_bytes(), b.finalize().into_bytes());
    }

    #[test]
    fn debug_output_hides_keys_and_seeds() {
        let k = keys(0xAB);
        assert_eq!(format!("{k:?}"), "FingerprintKeys(..)");
        let p = k.plan("a.example", false);
        let shown = format!("{p:?}");
        assert!(!shown.contains("seed"));
    }
}
