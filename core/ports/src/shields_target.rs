use crate::PortError;

/// Rule formats an engine can accept from the core's filter pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleFormat {
    /// WebKit content-blocker JSON (`WKContentRuleList`): one rule list, a
    /// JSON array, per line. Load every list; WebKit limits the size of each.
    WebKitContentRules,
    /// Rules consumed by the built-in GeckoView extension.
    GeckoExtension,
    /// No precompiled rules: the engine asks the core per request.
    PerRequestMatcher,
}

/// A compiled rule bundle ready to hand to the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulePayload {
    /// Format of `bytes`.
    pub format: RuleFormat,
    /// Serialized rules in `format`.
    pub bytes: Vec<u8>,
}

/// Applies compiled filter rules inside the engine.
///
/// # Contract
/// - `accepted_formats` is non-empty and constant.
/// - `apply` with a format not in `accepted_formats` returns
///   [`PortError::Unsupported`] and keeps the previous rules active.
/// - A successful `apply` replaces all previously applied rules.
pub trait ShieldsTarget: Send + Sync {
    /// Formats this target can apply, most preferred first.
    fn accepted_formats(&self) -> Vec<RuleFormat>;
    /// Replace the active rules.
    fn apply(&self, payload: &RulePayload) -> Result<(), PortError>;
}
