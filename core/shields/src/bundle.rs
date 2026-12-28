//! Signed filter-list bundles: the only form in which list updates are
//! accepted (security rule 6, ADR 0007).
//!
//! Layout, all integers big-endian:
//!
//! ```text
//! magic    8 bytes   "PBLIST\0\x01"
//! version  u64       strictly increasing per publisher
//! count    u16       number of lists, at most MAX_LISTS
//! count x  (category u8, len u32, len bytes of UTF-8 list text)
//! sig      64 bytes  Ed25519 over DOMAIN || every byte before sig
//! ```
//!
//! Nothing in the bundle is parsed before its signature verifies, and the
//! version must be newer than the installed one, so an attacker who can
//! serve old signed bundles cannot roll the rules back.

use std::fmt;

use ed25519_dalek::{Signature, VerifyingKey};

use crate::{Error, FilterList, MAX_LIST_BYTES, MAX_LISTS, Redirects, Resources};

/// Largest bundle accepted, in bytes. Checked before anything else, so a
/// hostile server cannot make the browser hash or hold more.
pub const MAX_BUNDLE_BYTES: usize = 32 * 1024 * 1024;

/// Most trusted keys (current and next, for rotation, with headroom).
pub const MAX_TRUSTED_KEYS: usize = 4;

const MAGIC: &[u8; 8] = b"PBLIST\0\x01";
/// Domain separation: a signature over a bundle is never valid for any
/// other message the same key might sign.
const DOMAIN: &[u8] = b"pb-shields/filter-bundle/v1";
const SIG_LEN: usize = 64;
const HEADER_LEN: usize = MAGIC.len() + 8 + 2;

/// Public keys allowed to sign bundles, shipped with the app.
#[derive(Clone)]
pub struct TrustedKeys(Vec<VerifyingKey>);

impl TrustedKeys {
    /// Parse 32-byte Ed25519 public keys. Rejects invalid and weak keys,
    /// an empty set, and more than [`MAX_TRUSTED_KEYS`].
    pub fn new(keys: &[[u8; 32]]) -> Result<Self, Error> {
        if keys.is_empty() || keys.len() > MAX_TRUSTED_KEYS {
            return Err(Error::InvalidTrustedKey);
        }
        keys.iter()
            .map(|k| {
                let key = VerifyingKey::from_bytes(k).map_err(|_| Error::InvalidTrustedKey)?;
                if key.is_weak() {
                    return Err(Error::InvalidTrustedKey);
                }
                Ok(key)
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl fmt::Debug for TrustedKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TrustedKeys({})", self.0.len())
    }
}

/// What a list in a bundle is for, so the user's settings can leave some
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListCategory {
    /// Ads and trackers (EasyList, EasyPrivacy). Always used.
    AdsAndTrackers,
    /// Cookie-consent pop-ups; used while `hide_cookie_banners` is on.
    CookieBanners,
    /// Not rules: the scriptlet resources (JSON) that `+js(...)` rules in
    /// the other lists run ([`Resources`], ADR 0012). Apps from before this
    /// category skip it.
    Resources,
}

impl ListCategory {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::AdsAndTrackers),
            1 => Some(Self::CookieBanners),
            2 => Some(Self::Resources),
            _ => None,
        }
    }

    fn to_byte(self) -> u8 {
        match self {
            Self::AdsAndTrackers => 0,
            Self::CookieBanners => 1,
            Self::Resources => 2,
        }
    }
}

/// A bundle whose signature verified, ready to [`compile`](crate::compile).
pub struct VerifiedBundle {
    /// The bundle's version; store it to reject older bundles later.
    pub version: u64,
    /// The lists it holds, with their category. Lists of a category this
    /// version does not know are left out (a newer publisher may add some).
    pub lists: Vec<(ListCategory, FilterList)>,
}

impl VerifiedBundle {
    /// The lists to compile: every ads-and-trackers list, plus cookie-banner
    /// lists when `cookie_banners` is on. Resources are not rules and are
    /// never included; take them first with
    /// [`resources`](Self::resources).
    pub fn select(self, cookie_banners: bool) -> Vec<FilterList> {
        self.lists
            .into_iter()
            .filter(|(c, _)| match c {
                ListCategory::AdsAndTrackers => true,
                ListCategory::CookieBanners => cookie_banners,
                ListCategory::Resources => false,
            })
            .map(|(_, l)| l)
            .collect()
    }

    /// The redirect resources in the bundle, checked (ADR 0014). Empty
    /// when it has none, so `$redirect=` rules just block.
    pub fn redirects(&self) -> Result<Redirects, Error> {
        let mut all = Redirects::default();
        for (_, list) in self
            .lists
            .iter()
            .filter(|(c, _)| *c == ListCategory::Resources)
        {
            all.append(Redirects::parse(list.text())?)?;
        }
        Ok(all)
    }

    /// The scriptlet resources in the bundle, checked. Empty when it has
    /// none, so `+js(...)` rules inject nothing.
    pub fn resources(&self) -> Result<Resources, Error> {
        let mut all = Resources::default();
        for (_, list) in self
            .lists
            .iter()
            .filter(|(c, _)| *c == ListCategory::Resources)
        {
            all.append(Resources::parse(list.text())?)?;
        }
        Ok(all)
    }
}

impl fmt::Debug for VerifiedBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "VerifiedBundle(version: {}, lists: {})",
            self.version,
            self.lists.len()
        )
    }
}

/// Check a downloaded bundle and unpack its lists.
///
/// Fails unless the size is within [`MAX_BUNDLE_BYTES`], a trusted key's
/// signature verifies (strict Ed25519, no malleable signatures), the
/// version is newer than `installed`, and every list is valid UTF-8 within
/// the list limits. Takes time linear in the bundle size: call it off the
/// UI thread, with compiling.
pub fn verify_bundle(
    bytes: &[u8],
    keys: &TrustedKeys,
    installed: Option<u64>,
) -> Result<VerifiedBundle, Error> {
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(Error::BundleTooLarge {
            bytes: bytes.len(),
            limit: MAX_BUNDLE_BYTES,
        });
    }
    let split = bytes
        .len()
        .checked_sub(SIG_LEN)
        .filter(|&n| n >= HEADER_LEN)
        .ok_or(Error::BundleMalformed)?;
    let (body, sig) = bytes.split_at(split);
    let sig = Signature::from_slice(sig).map_err(|_| Error::BadSignature)?;
    let message = bundle_signing_message(body);
    if !keys
        .0
        .iter()
        .any(|k| k.verify_strict(&message, &sig).is_ok())
    {
        return Err(Error::BadSignature);
    }
    parse_body(body, installed)
}

fn parse_body(body: &[u8], installed: Option<u64>) -> Result<VerifiedBundle, Error> {
    let mut r = Reader(body);
    if r.take(MAGIC.len())? != MAGIC {
        return Err(Error::BundleMalformed);
    }
    let version = u64::from_be_bytes(r.array()?);
    if let Some(installed) = installed
        && version <= installed
    {
        return Err(Error::StaleBundle {
            offered: version,
            installed,
        });
    }
    let count = usize::from(u16::from_be_bytes(r.array()?));
    if count > MAX_LISTS {
        return Err(Error::TooManyLists {
            count,
            limit: MAX_LISTS,
        });
    }
    let mut lists = Vec::with_capacity(count);
    for _ in 0..count {
        let [category_byte] = r.array()?;
        let len =
            usize::try_from(u32::from_be_bytes(r.array()?)).map_err(|_| Error::BundleMalformed)?;
        if len > MAX_LIST_BYTES {
            return Err(Error::ListTooLarge {
                bytes: len,
                limit: MAX_LIST_BYTES,
            });
        }
        let text = std::str::from_utf8(r.take(len)?).map_err(|_| Error::BundleMalformed)?;
        if let Some(category) = ListCategory::from_byte(category_byte) {
            lists.push((category, FilterList::new(text)?));
        }
    }
    if !r.0.is_empty() {
        return Err(Error::BundleMalformed);
    }
    Ok(VerifiedBundle { version, lists })
}

/// Bounds-checked reads over the signed body.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.0.len() {
            return Err(Error::BundleMalformed);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::BundleMalformed)
    }
}

/// The signed part of a bundle, for tools and tests that build bundles:
/// the list publisher signs `DOMAIN || body` offline and appends the
/// signature. The browser never signs.
pub fn bundle_signing_message(body: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAIN.len() + body.len());
    m.extend_from_slice(DOMAIN);
    m.extend_from_slice(body);
    m
}

/// Build an unsigned bundle body from list texts (publisher side).
pub fn bundle_body(version: u64, lists: &[(ListCategory, &str)]) -> Result<Vec<u8>, Error> {
    if lists.len() > MAX_LISTS {
        return Err(Error::TooManyLists {
            count: lists.len(),
            limit: MAX_LISTS,
        });
    }
    let total: usize = lists.iter().map(|(_, l)| l.len() + 5).sum();
    let mut out = Vec::with_capacity(HEADER_LEN + total);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(
        &u16::try_from(lists.len())
            .map_err(|_| Error::BundleMalformed)?
            .to_be_bytes(),
    );
    for (category, l) in lists {
        if l.len() > MAX_LIST_BYTES {
            return Err(Error::ListTooLarge {
                bytes: l.len(),
                limit: MAX_LIST_BYTES,
            });
        }
        let len = u32::try_from(l.len()).map_err(|_| Error::BundleMalformed)?;
        out.push(category.to_byte());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(l.as_bytes());
    }
    Ok(out)
}
