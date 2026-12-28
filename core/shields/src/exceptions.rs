use crate::Error;

/// Most sites that can have shields turned off.
pub const MAX_SITE_EXCEPTIONS: usize = 1_000;
/// Longest host name accepted (DNS limit).
pub const MAX_HOST_BYTES: usize = 253;

/// Sites where the user turned shields off. A site covers its subdomains:
/// an exception for `example.com` also applies on `news.example.com`.
///
/// Hosts are stored sorted, in lowercase ASCII (IDN as punycode), so
/// lookups are a few binary searches with no allocation.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SiteExceptions {
    hosts: Vec<String>,
}

impl SiteExceptions {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build from hosts, rejecting the whole set if one is invalid.
    pub fn from_hosts<I, S>(hosts: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut set = Self::new();
        for host in hosts {
            set.insert(host.as_ref())?;
        }
        Ok(set)
    }

    /// Add a site. Returns whether it was new. A leading `www.` is dropped:
    /// `www.example.com` and `example.com` are the same site, as in
    /// [`covers_host`](Self::covers_host).
    pub fn insert(&mut self, host: &str) -> Result<bool, Error> {
        let host = site_of(host);
        if !is_valid_host(host) {
            return Err(Error::InvalidHost);
        }
        match self.hosts.binary_search_by(|h| h.as_str().cmp(host)) {
            Ok(_) => Ok(false),
            Err(_) if self.hosts.len() >= MAX_SITE_EXCEPTIONS => Err(Error::TooManyExceptions {
                limit: MAX_SITE_EXCEPTIONS,
            }),
            Err(i) => {
                self.hosts.insert(i, host.to_owned());
                Ok(true)
            }
        }
    }

    /// Remove a site. Returns whether it was present.
    pub fn remove(&mut self, host: &str) -> bool {
        let host = site_of(host);
        match self.hosts.binary_search_by(|h| h.as_str().cmp(host)) {
            Ok(i) => {
                self.hosts.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// Whether exactly this site has an exception.
    pub fn contains(&self, host: &str) -> bool {
        let host = site_of(host);
        self.hosts
            .binary_search_by(|h| h.as_str().cmp(host))
            .is_ok()
    }

    /// Whether shields are off for pages at `page_url`: its host or a parent
    /// domain has an exception.
    pub fn covers_url(&self, page_url: &str) -> bool {
        if self.hosts.is_empty() {
            return false;
        }
        let Some(host) = host_of(page_url) else {
            return false;
        };
        self.covers_host(host)
    }

    /// Whether shields are off on `host`: it or a parent domain has an
    /// exception. A leading `www.` is ignored.
    pub fn covers_host(&self, host: &str) -> bool {
        if host.bytes().any(|b| b.is_ascii_uppercase()) {
            return self.covers_lowercase_host(&host.to_ascii_lowercase());
        }
        self.covers_lowercase_host(host)
    }

    fn covers_lowercase_host(&self, host: &str) -> bool {
        let mut host = site_of(host);
        loop {
            if self.contains(host) {
                return true;
            }
            match host.split_once('.') {
                Some((_, parent)) if !parent.is_empty() => host = parent,
                _ => return false,
            }
        }
    }

    /// Sites in sorted order.
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// Number of sites.
    pub fn len(&self) -> usize {
        self.hosts.len()
    }

    /// Whether no site has an exception.
    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }
}

// Hosts are browsing data: print the count only.
impl std::fmt::Debug for SiteExceptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SiteExceptions({} sites)", self.hosts.len())
    }
}

/// Lowercase DNS name (letters, digits, `-`, dots between non-empty
/// labels), or a bracketed IPv6 literal.
fn is_valid_host(host: &str) -> bool {
    if host.is_empty() || host.len() > MAX_HOST_BYTES {
        return false;
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b':');
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// The host of an absolute URL, without allocating: the text between
/// `://` and the first `/`, `?` or `#`, minus user info and port.
fn host_of(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    if authority.starts_with('[') {
        let close = authority.find(']')?;
        return Some(&authority[..=close]);
    }
    let host = authority.split_once(':').map_or(authority, |(h, _)| h);
    // `example.com.` is the same site as `example.com`.
    let host = host.strip_suffix('.').unwrap_or(host);
    let host = site_of(host);
    (!host.is_empty()).then_some(host)
}

/// The site a host belongs to for exceptions: without a leading `www.`.
fn site_of(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(hosts: &[&str]) -> SiteExceptions {
        SiteExceptions::from_hosts(hosts).unwrap()
    }

    #[test]
    fn a_site_exception_covers_its_subdomains_but_not_lookalikes() {
        let s = set(&["example.com"]);
        assert!(s.covers_url("https://example.com/a"));
        assert!(s.covers_url("https://www.example.com/"));
        assert!(s.covers_url("https://news.example.com:8443/x?y#z"));
        assert!(s.covers_url("https://user:pw@EXAMPLE.com/"));
        assert!(s.covers_url("https://example.com./"));
        assert!(!s.covers_url("https://badexample.com/"));
        assert!(!s.covers_url("https://example.com.evil.test/"));
        assert!(!s.covers_url("https://evil.test/?example.com"));
        assert!(!s.covers_url("not a url"));
    }

    #[test]
    fn insert_and_remove_keep_the_set_sorted_and_unique() {
        let mut s = SiteExceptions::new();
        assert_eq!(s.insert("b.test"), Ok(true));
        assert_eq!(s.insert("a.test"), Ok(true));
        assert_eq!(s.insert("a.test"), Ok(false));
        assert_eq!(s.hosts(), ["a.test", "b.test"]);
        assert!(s.remove("a.test"));
        assert!(!s.remove("a.test"));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn invalid_hosts_are_rejected() {
        let mut s = SiteExceptions::new();
        for bad in [
            "",
            "Example.com",
            "a..b",
            ".a.b",
            "-a.b",
            "a b",
            "a/b",
            "a\"b",
            "[zz]",
            &"a".repeat(254),
        ] {
            assert_eq!(s.insert(bad), Err(Error::InvalidHost), "{bad}");
        }
        assert!(s.is_empty());
        assert_eq!(s.insert("[::1]"), Ok(true));
        assert!(s.covers_url("http://[::1]:8080/"));
    }

    #[test]
    fn the_number_of_exceptions_is_bounded() {
        let mut s = SiteExceptions::new();
        for n in 0..MAX_SITE_EXCEPTIONS {
            s.insert(&format!("s{n}.test")).unwrap();
        }
        assert_eq!(
            s.insert("one-more.test"),
            Err(Error::TooManyExceptions {
                limit: MAX_SITE_EXCEPTIONS
            })
        );
    }

    #[test]
    fn regression_exception_for_www_host_applies_to_that_host() {
        let mut s = set(&["www.example.com"]);
        assert!(s.covers_url("https://www.example.com/"));
        assert!(s.covers_url("https://example.com/"));
        assert!(s.contains("www.example.com"));
        assert_eq!(s.hosts(), ["example.com"]);
        // Same site: adding the bare domain is not new, and either removes it.
        assert!(!s.insert("example.com").unwrap());
        assert!(s.remove("www.example.com"));
        assert!(!s.covers_url("https://www.example.com/"));
    }

    #[test]
    fn debug_output_hides_hosts() {
        let shown = format!("{:?}", set(&["secret.test"]));
        assert!(!shown.contains("secret"), "{shown}");
    }
}
