use url::Url;

use crate::Error;

/// Exact query-parameter names known to carry tracking identifiers.
const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "igshid",
    "mc_eid",
    "mc_cid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
];

/// Query-parameter prefixes known to carry campaign tracking data.
const TRACKING_PREFIXES: &[&str] = &["utm_"];

/// Result of [`clean_url`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedUrl {
    /// The URL with tracking parameters removed.
    pub url: String,
    /// How many parameters were removed (for the shields counter).
    pub removed: usize,
}

/// Whether a query-parameter name is a known tracker. Case-insensitive.
pub fn is_tracking_param(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    TRACKING_PARAMS.contains(&lower.as_str())
        || TRACKING_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Remove known tracking parameters from `input`.
///
/// The fragment, the order of the remaining parameters and their encoding are
/// preserved. If no parameter is removed, the URL is returned as parsed.
/// Only `&` separates parameters; legacy `;`-separated queries are left as is.
pub fn clean_url(input: &str) -> Result<CleanedUrl, Error> {
    let mut url = Url::parse(input).map_err(|_| Error::InvalidUrl)?;

    let Some(query) = url.query() else {
        return Ok(CleanedUrl {
            url: url.into(),
            removed: 0,
        });
    };

    // Work on the raw `name=value` pairs so kept parameters stay byte-identical.
    let mut removed = 0;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let raw_name = pair.split('=').next().unwrap_or_default();
            let name: String = url::form_urlencoded::parse(raw_name.as_bytes())
                .next()
                .map(|(k, _)| k.into_owned())
                .unwrap_or_default();
            let drop = is_tracking_param(&name);
            removed += usize::from(drop);
            !drop
        })
        .collect();

    if removed > 0 {
        let new_query = kept.join("&");
        url.set_query((!new_query.is_empty()).then_some(new_query.as_str()));
    }

    Ok(CleanedUrl {
        url: url.into(),
        removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(s: &str) -> CleanedUrl {
        clean_url(s).unwrap()
    }

    #[test]
    fn removes_utm_params_and_keeps_others() {
        let c = clean("https://ex.com/a?id=7&utm_source=x&utm_medium=y&q=z");
        assert_eq!(c.url, "https://ex.com/a?id=7&q=z");
        assert_eq!(c.removed, 2);
    }

    #[test]
    fn removes_click_ids() {
        let c = clean("https://ex.com/?fbclid=abc&gclid=def&msclkid=ghi");
        assert_eq!(c.url, "https://ex.com/");
        assert_eq!(c.removed, 3);
    }

    #[test]
    fn drops_question_mark_when_all_params_removed() {
        assert_eq!(
            clean("https://ex.com/p?utm_source=x").url,
            "https://ex.com/p"
        );
    }

    #[test]
    fn preserves_fragment() {
        assert_eq!(
            clean("https://ex.com/p?fbclid=1&a=2#section").url,
            "https://ex.com/p?a=2#section"
        );
    }

    #[test]
    fn matching_is_case_insensitive() {
        assert_eq!(clean("https://ex.com/?UTM_Source=x&FBCLID=1").removed, 2);
    }

    #[test]
    fn keeps_encoding_of_remaining_params() {
        assert_eq!(
            clean("https://ex.com/?q=a%20b&utm_x=1").url,
            "https://ex.com/?q=a%20b"
        );
    }

    #[test]
    fn leaves_url_without_query_unchanged() {
        let c = clean("https://ex.com/path");
        assert_eq!(c.url, "https://ex.com/path");
        assert_eq!(c.removed, 0);
    }

    #[test]
    fn does_not_strip_params_that_only_contain_a_tracker_name() {
        assert_eq!(clean("https://ex.com/?my_gclid=1").removed, 0);
    }

    #[test]
    fn rejects_relative_url() {
        assert_eq!(clean_url("/just/a/path"), Err(Error::InvalidUrl));
    }
}
