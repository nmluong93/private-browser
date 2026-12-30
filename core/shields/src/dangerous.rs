//! Known phishing and malware sites (ADR 0032).
//!
//! The list holds no names, only the first 8 bytes of each domain's SHA-256,
//! sorted: a quarter of a million sites fit in 2 MB and a lookup is a few
//! hashes and binary searches. Two names share such a prefix by chance about
//! once in 10^13 lookups.

use sha2::{Digest, Sha256};

use crate::Error;

/// Most sites a list may hold (8 MB).
pub const MAX_DANGEROUS_SITES: usize = 1_000_000;

const MAGIC: &[u8; 8] = b"PBSITES1";
const ENTRY: usize = 8;

/// Longest host looked up; DNS names are at most 253 bytes.
const MAX_HOST_BYTES: usize = 253;

/// Domains known to be dangerous. Each covers its subdomains.
#[derive(Clone, PartialEq, Eq)]
pub struct DangerousSites {
    /// Sorted, without duplicates.
    prefixes: Vec<u64>,
}

impl DangerousSites {
    /// Read a list made by `tools/lists/dangerous.py`: the magic bytes, then
    /// the entries in ascending order, big-endian. Anything else is refused,
    /// an empty list too: it would look like protection and give none.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let entries = bytes.strip_prefix(MAGIC).ok_or(Error::SitesMalformed)?;
        let (entries, rest) = entries.as_chunks::<ENTRY>();
        if entries.is_empty() || !rest.is_empty() || entries.len() > MAX_DANGEROUS_SITES {
            return Err(Error::SitesMalformed);
        }
        let prefixes: Vec<u64> = entries.iter().map(|e| u64::from_be_bytes(*e)).collect();
        if !prefixes.is_sorted_by(|a, b| a < b) {
            return Err(Error::SitesMalformed);
        }
        Ok(Self { prefixes })
    }

    /// Whether `host` (lowercase, no trailing dot) or a domain above it is
    /// listed. Looks no higher than the registrable domain, so an entry for
    /// a public suffix such as `github.io` never covers other people's sites.
    pub fn contains(&self, host: &str) -> bool {
        if host.is_empty() || host.len() > MAX_HOST_BYTES {
            return false;
        }
        let is_ip = host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok();
        let top = if is_ip {
            host
        } else {
            psl::domain_str(host).unwrap_or(host)
        };
        let mut name = host;
        loop {
            if self.prefixes.binary_search(&prefix(name)).is_ok() {
                return true;
            }
            if name.len() <= top.len() {
                return false;
            }
            match name.split_once('.') {
                Some((_, parent)) => name = parent,
                None => return false,
            }
        }
    }

    /// Number of sites.
    pub fn len(&self) -> usize {
        self.prefixes.len()
    }

    /// Never true for a parsed list.
    pub fn is_empty(&self) -> bool {
        self.prefixes.is_empty()
    }
}

impl std::fmt::Debug for DangerousSites {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DangerousSites({})", self.prefixes.len())
    }
}

fn prefix(name: &str) -> u64 {
    let digest = Sha256::digest(name.as_bytes());
    digest
        .iter()
        .take(ENTRY)
        .fold(0, |n, b| (n << 8) | u64::from(*b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(names: &[&str]) -> Vec<u8> {
        let mut entries: Vec<u64> = names.iter().map(|n| prefix(n)).collect();
        entries.sort_unstable();
        let mut out = MAGIC.to_vec();
        entries
            .iter()
            .for_each(|e| out.extend_from_slice(&e.to_be_bytes()));
        out
    }

    fn list(names: &[&str]) -> DangerousSites {
        DangerousSites::parse(&bytes(names)).unwrap()
    }

    /// The same bytes as in `tools/lists/test_dangerous.py`: the script that
    /// writes the list and the code that reads it must agree.
    #[test]
    fn reads_what_the_list_builder_writes() {
        let entry = [0xa3, 0x79, 0xa6, 0xf6, 0xee, 0xaf, 0xb9, 0xa5];
        let sites = DangerousSites::parse(&[MAGIC.as_slice(), &entry].concat()).unwrap();
        assert!(sites.contains("example.com"));
        assert_eq!(sites.len(), 1);
    }

    #[test]
    fn a_listed_site_covers_its_subdomains_and_nothing_else() {
        let s = list(&["evil.test", "bad.shop.example", "192.0.2.7"]);
        for host in [
            "evil.test",
            "login.evil.test",
            "a.b.evil.test",
            "x.bad.shop.example",
            "192.0.2.7",
        ] {
            assert!(s.contains(host), "{host}");
        }
        for host in [
            "notevil.test",
            "test",
            "shop.example",
            "evil.test.example",
            "192.0.2.8",
            "7",
            "",
        ] {
            assert!(!s.contains(host), "{host}");
        }
    }

    #[test]
    fn an_entry_for_a_public_suffix_covers_nobody_elses_site() {
        let s = list(&["github.io", "co.uk", "evil.github.io"]);
        assert!(!s.contains("me.github.io"));
        assert!(!s.contains("bbc.co.uk"));
        assert!(s.contains("evil.github.io"));
        assert!(s.contains("a.evil.github.io"));
    }

    #[test]
    fn damaged_lists_are_refused() {
        let good = bytes(&["a.test", "b.test"]);
        let mut twice = good.clone();
        twice.extend_from_slice(&good[MAGIC.len()..]);
        let mut unsorted = good.clone();
        unsorted[MAGIC.len()..].rotate_left(ENTRY);
        for bad in [
            &b""[..],
            &MAGIC[..],
            &good[1..],
            &good[..good.len() - 1],
            &twice,
            &unsorted,
        ] {
            assert_eq!(DangerousSites::parse(bad), Err(Error::SitesMalformed));
        }
    }

    #[test]
    fn debug_output_shows_the_count_only() {
        assert_eq!(format!("{:?}", list(&["evil.test"])), "DangerousSites(1)");
    }
}
