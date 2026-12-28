//! "Forget this site" for history, and the marker that makes Burn
//! crash-safe (ADR 0020).

use rusqlite::params;

use crate::{DataStore, Error, MAX_HISTORY};

/// Table whose presence means a Burn started and has not finished.
const BURN_PENDING: &str = "burn_pending";

/// Longest site name accepted, as DNS allows.
const MAX_SITE_BYTES: usize = 253;

impl DataStore {
    /// Forget every history page on `site` or its subdomains (the site as
    /// `pb_privacy::site_host` gives it: lowercase, without `www.`).
    /// Bookmarks stay. Decrypts every page to find them, so it runs on the
    /// store's background queue. Returns how many pages were removed.
    /// A page that fails to decrypt (a damaged row) cannot be matched and
    /// is kept, as in `history_rows`; Burn still removes it.
    pub fn forget_site(&mut self, site: &str) -> Result<usize, Error> {
        let site = check_site(site)?;
        self.load_order()?;
        let doomed: Vec<Vec<u8>> = self
            .history_rows(MAX_HISTORY, 0)?
            .into_iter()
            .filter(|(_, e)| url_host(&e.url).is_some_and(|h| on_site(h, &site)))
            .map(|(key, _)| key.to_vec())
            .collect();
        if !doomed.is_empty() {
            let tx = self.conn.transaction()?;
            {
                let mut stmt = tx.prepare_cached("DELETE FROM history WHERE url_key = ?1")?;
                for key in &doomed {
                    stmt.execute(params![key])?;
                }
            }
            tx.commit()?;
            self.unindex_history(&doomed);
        }
        // Even when nothing matched, like every delete: a retry after a
        // failed scrub still scrubs what the first attempt deleted.
        self.scrub_wal()?;
        Ok(doomed.len())
    }

    /// Record, durably, that a Burn is starting. Call it before
    /// `Core::burn`; until [`finish_burn`](Self::finish_burn) runs,
    /// [`burn_pending`](Self::burn_pending) reports it after any crash, so
    /// the next launch burns again instead of restoring burned tabs or
    /// history.
    pub fn begin_burn(&mut self) -> Result<(), Error> {
        // A full sync for this one commit: the marker must outlive a power
        // loss, not only an app crash. `fullfsync` makes it reach the
        // drive itself on Apple systems (a no-op elsewhere).
        let sync: i64 = self
            .conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))?;
        let full: i64 = self.conn.query_row("PRAGMA fullfsync", [], |r| r.get(0))?;
        self.conn.pragma_update(None, "synchronous", "FULL")?;
        self.conn.pragma_update(None, "fullfsync", true)?;
        let result = self.conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {BURN_PENDING} (x INTEGER)"
        ));
        self.conn.pragma_update(None, "synchronous", sync)?;
        self.conn.pragma_update(None, "fullfsync", full)?;
        Ok(result?)
    }

    /// Whether a Burn started and did not finish (the app stopped part
    /// way). Cheap: one lookup in the schema.
    pub fn burn_pending(&self) -> Result<bool, Error> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [BURN_PENDING],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// The Burn is complete: history is cleared, and the shell deleted the
    /// saved session and saved the settings again. Clears the marker.
    pub fn finish_burn(&mut self) -> Result<(), Error> {
        self.conn
            .execute_batch(&format!("DROP TABLE IF EXISTS {BURN_PENDING}"))?;
        Ok(())
    }
}

/// `site` in lowercase, if it can be a URL host: anything the URL parser
/// keeps in a host (so every `site_host` output passes), but no empty
/// label, nothing that ends a host (`/ ? # @ :` outside an IPv6 literal),
/// no wildcard, space, control or non-ASCII byte.
fn check_site(site: &str) -> Result<String, Error> {
    let site = site.trim_end_matches('.').to_ascii_lowercase();
    let ipv6 = site.len() > 2
        && site.starts_with('[')
        && site.ends_with(']')
        && site[1..site.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'));
    let host = !site.is_empty()
        && site.split('.').all(|l| !l.is_empty())
        && site.bytes().all(|b| {
            b.is_ascii_graphic()
                && !matches!(
                    b,
                    b'/' | b'?' | b'#' | b'@' | b':' | b'*' | b'[' | b']' | b'\\' | b'%'
                )
        });
    if site.len() <= MAX_SITE_BYTES && (ipv6 || host) {
        Ok(site)
    } else {
        Err(Error::InvalidSite)
    }
}

/// The host of a stored page URL. Stored URLs were normalised by the
/// core (`url` crate output), so the host follows `scheme://`, after any
/// user info and before any port, path, query or fragment.
fn url_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') {
        host.split_inclusive(']').next()?
    } else {
        host.split(':').next()?
    };
    Some(host.trim_end_matches('.'))
}

/// `host` is `site` or one of its subdomains, compared ignoring case.
fn on_site(host: &str, site: &str) -> bool {
    let host = host.as_bytes();
    let site = site.as_bytes();
    host.eq_ignore_ascii_case(site)
        || host.len() > site.len()
            && host[host.len() - site.len() - 1] == b'.'
            && host[host.len() - site.len()..].eq_ignore_ascii_case(site)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_come_from_normalised_urls() {
        for (url, host) in [
            ("https://a.example/x", "a.example"),
            ("https://u:p@a.example:8443/x?q#f", "a.example"),
            ("http://[::1]:80/", "[::1]"),
            ("https://a.example.?x", "a.example"),
            ("https://a.example#frag", "a.example"),
        ] {
            assert_eq!(url_host(url), Some(host), "{url}");
        }
        assert_eq!(url_host("not a url"), None);
    }

    #[test]
    fn a_site_covers_its_subdomains_only() {
        assert!(on_site("example.com", "example.com"));
        assert!(on_site("www.EXAMPLE.com", "example.com"));
        assert!(on_site("a.b.example.com", "example.com"));
        assert!(!on_site("badexample.com", "example.com"));
        assert!(!on_site("example.com.evil", "example.com"));
        assert!(!on_site("com", "example.com"));
    }

    #[test]
    fn only_host_names_are_sites() {
        assert_eq!(check_site("Example.COM.").unwrap(), "example.com");
        for ok in [
            "a!b.example.com",
            "a~b.example",
            "xn--bcher-kva.example",
            "[::1]",
            "10.0.0.1",
        ] {
            assert!(check_site(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            ".",
            "a..b",
            "a b",
            "a/b",
            "*.a",
            "x".repeat(300).as_str(),
        ] {
            assert_eq!(check_site(bad), Err(Error::InvalidSite), "{bad:?}");
        }
    }
}
