use std::fmt;

/// Longest URL prefix the matcher inspects, in bytes. Longer URLs are
/// matched on this prefix, which bounds regex work on hostile input.
pub const MAX_URL_BYTES: usize = 32 * 1024;

/// What kind of resource a request loads, as reported by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceType {
    /// A top-level page.
    Document,
    /// A frame or iframe.
    Subdocument,
    /// A script.
    Script,
    /// A stylesheet.
    Stylesheet,
    /// An image.
    Image,
    /// A web font.
    Font,
    /// Audio or video.
    Media,
    /// `XMLHttpRequest` or `fetch`.
    Xhr,
    /// A WebSocket connection.
    WebSocket,
    /// A ping or beacon.
    Ping,
    /// A new tab or window a page opens.
    Popup,
    /// Anything else.
    Other,
}

impl ResourceType {
    /// The request-type name `adblock-rust` understands.
    pub(crate) fn as_adblock_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Script => "script",
            Self::Stylesheet => "stylesheet",
            Self::Image => "image",
            Self::Font => "font",
            Self::Media => "media",
            Self::Xhr => "xmlhttprequest",
            Self::WebSocket => "websocket",
            Self::Ping => "ping",
            Self::Popup => "popup",
            Self::Other => "other",
        }
    }
}

/// A network request the engine asks the core about.
///
/// URLs come from web content and are untrusted. `Debug` never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct RequestInfo {
    url: String,
    source_url: String,
    resource_type: ResourceType,
}

impl RequestInfo {
    /// A request for `url`, made by the page at `source_url`.
    pub fn new(
        url: impl Into<String>,
        source_url: impl Into<String>,
        resource_type: ResourceType,
    ) -> Self {
        Self {
            url: url.into(),
            source_url: source_url.into(),
            resource_type,
        }
    }

    /// The requested URL.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// URL of the page that made the request.
    pub fn source_url(&self) -> &str {
        &self.source_url
    }

    /// Kind of resource.
    pub fn resource_type(&self) -> ResourceType {
        self.resource_type
    }
}

impl fmt::Debug for RequestInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestInfo")
            .field("resource_type", &self.resource_type)
            .finish_non_exhaustive()
    }
}

/// The matcher's answer for one request.
#[derive(Clone, PartialEq, Eq)]
pub enum Decision {
    /// Let the request through.
    Allow,
    /// Cancel the request.
    Block,
    /// Cancel the request and answer it with this `data:` URL instead (a
    /// harmless stand-in from the signed bundle, ADR 0014). Engines that
    /// cannot serve it treat this as [`Decision::Block`].
    Redirect(String),
}

impl Decision {
    /// Whether the original request must not reach the network (blocked
    /// or redirected).
    pub fn blocks(&self) -> bool {
        !matches!(self, Self::Allow)
    }
}

// A redirect body is list content, not user data, but it can be large:
// print only the kind.
impl std::fmt::Debug for Decision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Allow => write!(f, "Allow"),
            Self::Block => write!(f, "Block"),
            Self::Redirect(url) => write!(f, "Redirect({} bytes)", url.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_contains_urls() {
        let req = RequestInfo::new(
            "https://tracker.example/pixel?uid=42",
            "https://news.example/story",
            ResourceType::Image,
        );
        let shown = format!("{req:?}");
        assert!(!shown.contains("tracker"), "{shown}");
        assert!(!shown.contains("news"), "{shown}");
        assert!(!shown.contains("uid"), "{shown}");
        assert!(shown.contains("Image"), "{shown}");
    }

    #[test]
    fn every_resource_type_maps_to_a_distinct_adblock_name() {
        let all = [
            ResourceType::Document,
            ResourceType::Subdocument,
            ResourceType::Script,
            ResourceType::Stylesheet,
            ResourceType::Image,
            ResourceType::Font,
            ResourceType::Media,
            ResourceType::Xhr,
            ResourceType::WebSocket,
            ResourceType::Ping,
            ResourceType::Popup,
            ResourceType::Other,
        ];
        let names: std::collections::HashSet<_> = all.iter().map(|t| t.as_adblock_str()).collect();
        assert_eq!(names.len(), all.len());
    }
}
