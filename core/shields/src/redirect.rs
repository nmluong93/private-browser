//! Redirect resources: harmless stand-ins (an empty script, a 1x1 image,
//! silent media) that a `$redirect=` rule serves instead of a blocked
//! request, so a page that waits for a tracker's script or pixel keeps
//! working (ADR 0014).
//!
//! Like scriptlets they come only from the signed bundle's resources
//! ([`ListCategory::Resources`](crate::ListCategory)); a rule can only name
//! one. Only per-request engines can serve them: declarative engines just
//! block.

use adblock::resources::{MimeType, Resource, ResourceType};

use crate::Error;
use crate::scriptlet::{is_privileged, parse_checked};

/// Redirect resources from a signed bundle, checked.
#[derive(Clone, Default)]
pub struct Redirects(Vec<Resource>);

impl Redirects {
    /// Parse a resources list (the same JSON as
    /// [`Resources::parse`](crate::Resources::parse), with the same bounds)
    /// and keep the resources a request can be redirected to: plain
    /// content types (script, style, text, JSON, XML, HTML, GIF, PNG, MP3,
    /// MP4). Dropped: script helpers (`fn/javascript`), templates, unknown
    /// types, and anything needing a permission or named `trusted-*`.
    pub fn parse(json: &str) -> Result<Self, Error> {
        let mut kept = parse_checked(json)?;
        kept.retain(is_redirect);
        Ok(Self(kept))
    }

    /// Add `other`'s resources, keeping the total within
    /// [`MAX_RESOURCES`](crate::MAX_RESOURCES).
    pub fn append(&mut self, other: Redirects) -> Result<(), Error> {
        if self.0.len() + other.0.len() > crate::MAX_RESOURCES {
            return Err(Error::ResourcesMalformed);
        }
        self.0.extend(other.0);
        Ok(())
    }

    /// Number of redirect resources kept.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn into_inner(self) -> Vec<Resource> {
        self.0
    }
}

impl std::fmt::Debug for Redirects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Redirects({})", self.0.len())
    }
}

fn is_redirect(r: &Resource) -> bool {
    if is_privileged(r) {
        return false;
    }
    matches!(
        r.kind,
        ResourceType::Mime(
            MimeType::TextCss
                | MimeType::ImageGif
                | MimeType::TextHtml
                | MimeType::ApplicationJavascript
                | MimeType::ApplicationJson
                | MimeType::AudioMp3
                | MimeType::VideoMp4
                | MimeType::ImagePng
                | MimeType::TextPlain
                | MimeType::TextXml
        )
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn resource(name: &str, mime: &str, content: &str) -> String {
        format!(
            r#"{{"name":"{name}","aliases":[],"kind":{{"mime":"{mime}"}},"content":"{content}"}}"#
        )
    }

    #[test]
    fn keeps_plain_content_types_and_drops_helpers_and_templates() {
        let json = format!(
            "[{},{},{},{}]",
            resource(
                "noop.js",
                "application/javascript",
                "KGZ1bmN0aW9uKCl7fSkoKTs="
            ),
            resource("1x1.gif", "image/gif", "R0lGODlhAQABAAAAACw="),
            resource("helper.fn", "fn/javascript", "ZnVuY3Rpb24gaCgpe30="),
            r#"{"name":"tpl.js","aliases":[],"kind":"template","content":"e30="}"#,
        );
        let r = Redirects::parse(&json).unwrap();
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn drops_privileged_resources() {
        let json = format!(
            "[{}]",
            resource("trusted-noop.js", "application/javascript", "e30=")
        );
        assert!(Redirects::parse(&json).unwrap().is_empty());
    }

    #[test]
    fn rejects_bad_names_like_scriptlet_resources() {
        let json = format!(
            "[{}]",
            resource("../x.js", "application/javascript", "e30=")
        );
        assert_eq!(
            Redirects::parse(&json).unwrap_err(),
            Error::ResourcesMalformed
        );
    }

    #[test]
    fn append_is_bounded() {
        let one = format!("[{}]", resource("a.js", "application/javascript", "e30="));
        let mut all = Redirects::default();
        for _ in 0..crate::MAX_RESOURCES {
            all.append(Redirects::parse(&one).unwrap()).unwrap();
        }
        assert!(all.append(Redirects::parse(&one).unwrap()).is_err());
    }

    #[test]
    fn debug_shows_only_the_count() {
        let json = format!(
            "[{}]",
            resource("secret.js", "application/javascript", "e30=")
        );
        let shown = format!("{:?}", Redirects::parse(&json).unwrap());
        assert_eq!(shown, "Redirects(1)");
    }
}
