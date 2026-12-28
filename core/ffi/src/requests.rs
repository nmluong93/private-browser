#![forbid(unsafe_code)]
//! Per-request decisions with redirect stand-ins (ADR 0014).

use pb_api::{self as api, RequestInfo};

use crate::{RequestMatcher, ResourceKind};

/// What to do with one network request.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RequestDecision {
    /// Let it through.
    Allow,
    /// Cancel it.
    Block,
    /// Cancel it and answer with this `data:` URL (MIME type and base64
    /// body): an empty script, a 1x1 image or silent media from the signed
    /// bundle. An engine that cannot serve it cancels the request.
    Redirect {
        /// `data:<mime>;base64,<body>`.
        data_url: String,
    },
}

impl From<api::Decision> for RequestDecision {
    fn from(d: api::Decision) -> Self {
        match d {
            api::Decision::Allow => Self::Allow,
            api::Decision::Block => Self::Block,
            api::Decision::Redirect(data_url) => Self::Redirect { data_url },
        }
    }
}

// Bodies can be large; print only the kind.
impl std::fmt::Debug for RequestDecision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Allow => write!(f, "Allow"),
            Self::Block => write!(f, "Block"),
            Self::Redirect { data_url } => write!(f, "Redirect({} bytes)", data_url.len()),
        }
    }
}

#[uniffi::export]
impl RequestMatcher {
    /// Decide a request for `url` made by the page at `page_url`: allow,
    /// block, or block and serve a stand-in.
    pub fn decide(&self, url: String, page_url: String, kind: ResourceKind) -> RequestDecision {
        let request = RequestInfo::new(url, page_url, kind.into());
        self.shared.decide(&request).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_cross_the_boundary_unchanged() {
        assert_eq!(
            RequestDecision::from(api::Decision::Redirect("data:x".into())),
            RequestDecision::Redirect {
                data_url: "data:x".into()
            }
        );
        assert_eq!(
            RequestDecision::from(api::Decision::Block),
            RequestDecision::Block
        );
        assert_eq!(
            format!(
                "{:?}",
                RequestDecision::Redirect {
                    data_url: "data:abc".into()
                }
            ),
            "Redirect(8 bytes)"
        );
    }
}
