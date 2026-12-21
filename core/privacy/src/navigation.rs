use url::Url;

use crate::{Error, PrivacyPolicy, clean_url};

/// Schemes the user may navigate to. Everything else (`javascript:`, `file:`,
/// `data:`, ...) is rejected so no shell has to re-implement this check.
const ALLOWED_SCHEMES: &[&str] = &["https", "http"];

/// Validate and rewrite a URL the user asked to open, according to `policy`.
///
/// - rejects anything that is not an absolute `http(s)` URL;
/// - upgrades `http` to `https` when `https_only` is on;
/// - strips tracking parameters when `strip_tracking_params` is on.
pub fn prepare_navigation(input: &str, policy: &PrivacyPolicy) -> Result<String, Error> {
    let mut url = Url::parse(input).map_err(|_| Error::InvalidUrl)?;
    if !ALLOWED_SCHEMES.contains(&url.scheme()) {
        return Err(Error::DisallowedScheme);
    }
    if policy.https_only && url.scheme() == "http" {
        url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
        // An explicit :80 makes no sense after the upgrade.
        if url.port() == Some(80) {
            url.set_port(None).map_err(|()| Error::InvalidUrl)?;
        }
    }
    if policy.strip_tracking_params {
        return Ok(clean_url(url.as_str())?.url);
    }
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lenient() -> PrivacyPolicy {
        PrivacyPolicy {
            https_only: false,
            strip_tracking_params: false,
            ..PrivacyPolicy::default()
        }
    }

    #[test]
    fn rejects_non_web_schemes_with_any_policy() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,x",
        ] {
            assert_eq!(
                prepare_navigation(url, &PrivacyPolicy::default()),
                Err(Error::DisallowedScheme)
            );
            assert_eq!(
                prepare_navigation(url, &lenient()),
                Err(Error::DisallowedScheme)
            );
        }
    }

    #[test]
    fn upgrades_http_to_https_when_https_only() {
        assert_eq!(
            prepare_navigation("http://ex.com:80/a", &PrivacyPolicy::default()).unwrap(),
            "https://ex.com/a"
        );
    }

    #[test]
    fn keeps_http_when_https_only_is_off() {
        assert_eq!(
            prepare_navigation("http://ex.com/a", &lenient()).unwrap(),
            "http://ex.com/a"
        );
    }

    #[test]
    fn strips_tracking_params_only_when_enabled() {
        let url = "https://ex.com/?utm_source=x";
        assert_eq!(
            prepare_navigation(url, &PrivacyPolicy::default()).unwrap(),
            "https://ex.com/"
        );
        assert_eq!(prepare_navigation(url, &lenient()).unwrap(), url);
    }

    #[test]
    fn rejects_relative_input() {
        assert_eq!(
            prepare_navigation("ex.com", &PrivacyPolicy::default()),
            Err(Error::InvalidUrl)
        );
    }
}
