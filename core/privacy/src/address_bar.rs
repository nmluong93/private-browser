use url::Url;

use crate::{Error, PrivacyPolicy, prepare_navigation};

/// Longest address-bar input accepted, in bytes.
pub const MAX_INPUT_BYTES: usize = 8 * 1024;
/// Longest page URL the core stores or shows, in bytes.
pub const MAX_PAGE_URL_BYTES: usize = 64 * 1024;

/// Search engine used for address-bar searches. The default is DuckDuckGo.
/// All but Google promise not to profile their users; Google is offered only
/// as the user's own choice (ADR 0035).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SearchEngine {
    /// duckduckgo.com
    #[default]
    DuckDuckGo,
    /// startpage.com
    Startpage,
    /// search.brave.com
    BraveSearch,
    /// mojeek.com
    Mojeek,
    /// google.com; may link searches to the user
    Google,
}

impl SearchEngine {
    /// Every engine, in the order settings show them.
    pub const ALL: [SearchEngine; 5] = [
        Self::DuckDuckGo,
        Self::Startpage,
        Self::BraveSearch,
        Self::Mojeek,
        Self::Google,
    ];

    /// Stable identifier used in settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Startpage => "startpage",
            Self::BraveSearch => "brave",
            Self::Mojeek => "mojeek",
            Self::Google => "google",
        }
    }

    /// The engine with this [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }

    /// Whether the engine may save searches and link them to the user.
    pub(crate) fn may_profile(self) -> bool {
        match self {
            Self::DuckDuckGo | Self::Startpage | Self::BraveSearch | Self::Mojeek => false,
            Self::Google => true,
        }
    }

    fn base(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Startpage => "https://www.startpage.com/sp/search",
            Self::BraveSearch => "https://search.brave.com/search",
            Self::Mojeek => "https://www.mojeek.com/search",
            Self::Google => "https://www.google.com/search",
        }
    }

    fn query_key(self) -> &'static str {
        match self {
            Self::Startpage => "query",
            _ => "q",
        }
    }

    /// The search results URL for `query`.
    pub fn search_url(self, query: &str) -> String {
        let encoded: String = url::form_urlencoded::Serializer::new(String::new())
            .append_pair(self.query_key(), query)
            .finish();
        let mut out = String::with_capacity(self.base().len() + 1 + encoded.len());
        out.push_str(self.base());
        out.push('?');
        out.push_str(&encoded);
        out
    }
}

/// What the address bar resolved the input to.
#[derive(Clone, PartialEq, Eq)]
pub enum AddressInput {
    /// The input was a web address; load this prepared URL.
    Url(String),
    /// The input was a search; load this results URL.
    Search(String),
}

impl AddressInput {
    /// The URL to load either way.
    pub fn url(&self) -> &str {
        match self {
            Self::Url(u) | Self::Search(u) => u,
        }
    }

    /// Take the URL to load.
    pub fn into_url(self) -> String {
        match self {
            Self::Url(u) | Self::Search(u) => u,
        }
    }
}

impl std::fmt::Debug for AddressInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Url(_) => "Url",
            Self::Search(_) => "Search",
        })
    }
}

/// Schemes that are never loaded from the address bar, even though they
/// parse as URLs. Matched case-insensitively.
const BLOCKED_SCHEMES: &[&str] = &[
    "javascript",
    "data",
    "file",
    "blob",
    "vbscript",
    "about",
    "chrome",
    "view-source",
    "filesystem",
    "content",
    "intent",
    "ftp",
    "ws",
    "wss",
];

/// Turn what the user typed into the URL to load.
///
/// - `http(s)://...` goes through [`prepare_navigation`];
/// - a bare host such as `example.com/path`, `localhost:8080` or an IP
///   address becomes `https://...`;
/// - script and local schemes (`javascript:`, `file:`, `data:`, ...) are
///   rejected, so pasted code never runs;
/// - anything else is a search with the policy's search engine.
pub fn interpret_input(input: &str, policy: &PrivacyPolicy) -> Result<AddressInput, Error> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Error::InputTooLong);
    }
    let text = input.trim();
    if text.is_empty() {
        return Err(Error::EmptyInput);
    }
    if let Some(scheme) = explicit_scheme(text) {
        if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
            return prepare_navigation(text, policy).map(AddressInput::Url);
        }
        if BLOCKED_SCHEMES
            .iter()
            .any(|b| scheme.eq_ignore_ascii_case(b))
        {
            return Err(Error::DisallowedScheme);
        }
        // Other `word:` prefixes ("note: buy milk", "host:8080") fall through.
    }
    if looks_like_host(text)
        && let Ok(url) = prepare_navigation(&format!("https://{text}"), policy)
    {
        return Ok(AddressInput::Url(url));
    }
    Ok(AddressInput::Search(policy.search_engine.search_url(text)))
}

/// The text before the first `:`, if it is a valid scheme name.
fn explicit_scheme(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once(':')?;
    let mut chars = scheme.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    let rest_ok = chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    (first_ok && rest_ok).then_some(scheme)
}

/// Whether input without a scheme names a host: no spaces, and a host part
/// that is `localhost`, an IP address, or a dotted name with a letter TLD.
fn looks_like_host(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let authority = &text[..end];
    if authority.contains('@') || authority.is_empty() {
        return false;
    }
    if authority.starts_with('[') {
        return authority.contains(']');
    }
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
        .map_or(authority, |(h, _)| h);
    if host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let Some((name, tld)) = host.rsplit_once('.') else {
        return false;
    };
    !name.is_empty()
        && !name.starts_with('.')
        && tld.len() >= 2
        && tld.chars().all(|c| c.is_alphabetic() || c == '-')
        && !tld.starts_with('-')
}

/// Check a URL the engine reports for a tab before it is stored or shown.
///
/// Returns the normalized URL for `http(s)` URLs up to
/// [`MAX_PAGE_URL_BYTES`], and `None` for anything else (including
/// `about:blank`), so the UI shows no address rather than a misleading one.
pub fn validate_page_url(url: &str) -> Option<String> {
    if url.len() > MAX_PAGE_URL_BYTES {
        return None;
    }
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    let out: String = parsed.into();
    (out.len() <= MAX_PAGE_URL_BYTES).then_some(out)
}

/// The site a page belongs to, for per-site settings: the URL's host in
/// lowercase ASCII (IDN in punycode), without `www.`. `None` for non-web URLs.
pub fn site_host(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let host = host.strip_suffix('.').unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    Some(host.to_ascii_lowercase())
}

/// What the address bar shows for a page: its [`site_host`], with the port
/// when that is not the scheme's usual one (another server). Never any
/// other part of the URL, which the page chooses. `None` for non-web URLs.
pub fn display_host(url: &str) -> Option<String> {
    let mut host = site_host(url)?;
    if let Some(port) = Url::parse(url).ok()?.port() {
        host.push(':');
        host.push_str(&port.to_string());
    }
    Some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_an_unusual_port_is_shown() {
        let shown = |u: &str| display_host(u).unwrap();
        assert_eq!(shown("http://meet.example:81/room"), "meet.example:81");
        assert_eq!(shown("https://www.meet.example:8443/"), "meet.example:8443");
        assert_eq!(shown("https://meet.example:80/"), "meet.example:80");
        assert_eq!(shown("https://meet.example:443/"), "meet.example");
        assert_eq!(shown("http://www.meet.example:80/a"), "meet.example");
    }

    #[test]
    fn regression_a_page_cannot_put_its_path_in_the_address_bar() {
        for url in [
            "https://evil.example/a|/www.bank.example",
            "https://evil.example/%/www.bank.example",
            "https://bank.example@evil.example/",
            "https://evil.example/#^www.bank.example",
        ] {
            assert_eq!(display_host(url).as_deref(), Some("evil.example"));
        }
        let odd = display_host("https://my_evil.example/www.bank.example");
        assert_eq!(odd.as_deref(), Some("my_evil.example"));
        assert_eq!(display_host("blob:https://bank.example/1"), None);
        assert_eq!(display_host("not an address"), None);
    }

    fn p() -> PrivacyPolicy {
        PrivacyPolicy::default()
    }

    fn url(input: &str) -> String {
        match interpret_input(input, &p()) {
            Ok(AddressInput::Url(u)) => u,
            other => panic!("{input:?} gave {other:?}"),
        }
    }

    fn is_search(input: &str) -> bool {
        matches!(interpret_input(input, &p()), Ok(AddressInput::Search(_)))
    }

    #[test]
    fn full_urls_are_prepared_like_any_navigation() {
        assert_eq!(url("http://ex.com/?utm_source=x"), "https://ex.com/");
        assert_eq!(url("  HTTPS://Ex.com/a  "), "https://ex.com/a");
    }

    #[test]
    fn bare_hosts_become_https_urls() {
        assert_eq!(url("example.com"), "https://example.com/");
        assert_eq!(
            url("news.example.co.uk/a?b=1"),
            "https://news.example.co.uk/a?b=1"
        );
        assert_eq!(url("localhost:8080"), "https://localhost:8080/");
        assert_eq!(url("192.168.1.1"), "https://192.168.1.1/");
        assert_eq!(url("[::1]:3000/x"), "https://[::1]:3000/x");
        assert_eq!(url("bücher.example"), "https://xn--bcher-kva.example/");
    }

    #[test]
    fn everything_else_is_a_search() {
        for input in [
            "rust borrow checker",
            "privacy",
            "what is 1.5",
            "note: buy milk",
            "a.1",
            "user@example.com",
        ] {
            assert!(is_search(input), "{input}");
        }
    }

    #[test]
    fn searches_use_the_chosen_engine_and_encode_the_query() {
        let policy = PrivacyPolicy {
            search_engine: SearchEngine::Startpage,
            ..p()
        };
        let got = interpret_input("a&b c=d", &policy).unwrap();
        assert_eq!(
            got,
            AddressInput::Search("https://www.startpage.com/sp/search?query=a%26b+c%3Dd".into())
        );
        assert_eq!(
            SearchEngine::default().search_url("x"),
            "https://duckduckgo.com/?q=x"
        );
    }

    #[test]
    fn google_gets_the_search_terms_and_nothing_else() {
        assert_eq!(
            SearchEngine::Google.search_url("giá vàng & more"),
            "https://www.google.com/search?q=gi%C3%A1+v%C3%A0ng+%26+more"
        );
    }

    #[test]
    fn host_like_input_the_url_parser_rejects_is_searched() {
        // Looks like host:port, but the port is out of range.
        assert!(is_search("example.com:99999"));
        assert!(is_search("[not-an-ip]"));
    }

    #[test]
    fn script_and_local_schemes_are_rejected() {
        for input in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<script>",
            "file:///etc/passwd",
            "view-source:https://ex.com",
            "about:config",
        ] {
            assert_eq!(
                interpret_input(input, &p()),
                Err(Error::DisallowedScheme),
                "{input}"
            );
        }
    }

    #[test]
    fn empty_and_oversized_input_is_rejected() {
        assert_eq!(interpret_input("   ", &p()), Err(Error::EmptyInput));
        let long = "a".repeat(MAX_INPUT_BYTES + 1);
        assert_eq!(interpret_input(&long, &p()), Err(Error::InputTooLong));
    }

    #[test]
    fn search_engine_ids_round_trip() {
        for engine in SearchEngine::ALL {
            assert_eq!(SearchEngine::from_id(engine.id()), Some(engine));
        }
        assert_eq!(SearchEngine::from_id("tracker-search"), None);
    }

    #[test]
    fn page_urls_must_be_web_urls_within_bounds() {
        assert_eq!(
            validate_page_url("https://Ex.com/a").as_deref(),
            Some("https://ex.com/a")
        );
        assert_eq!(validate_page_url("about:blank"), None);
        assert_eq!(validate_page_url("javascript:alert(1)"), None);
        assert_eq!(validate_page_url("data:text/html,x"), None);
        let long = format!("https://ex.com/{}", "a".repeat(MAX_PAGE_URL_BYTES));
        assert_eq!(validate_page_url(&long), None);
    }

    #[test]
    fn site_host_is_lowercase_without_www() {
        assert_eq!(
            site_host("https://WWW.Example.com/a").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            site_host("https://sub.example.com").as_deref(),
            Some("sub.example.com")
        );
        assert_eq!(site_host("file:///x"), None);
        assert_eq!(
            site_host("https://example.com./").as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn debug_output_hides_the_url() {
        let shown = format!("{:?}", AddressInput::Url("https://secret.example/".into()));
        assert!(!shown.contains("secret"));
    }
}
