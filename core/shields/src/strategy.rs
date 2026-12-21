use pb_ports::{EngineCapabilities, RuleFormat};

use crate::Error;

/// How blocking rules reach the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockingStrategy {
    /// The engine asks the core's matcher about every request.
    PerRequest,
    /// Rules are compiled ahead of time into the given declarative format.
    Declarative(RuleFormat),
}

impl BlockingStrategy {
    /// Pick a strategy from the engine's capabilities and the formats its
    /// [`ShieldsTarget`](pb_ports::ShieldsTarget) accepts (most preferred first).
    ///
    /// Per-request matching is preferred because it supports the full filter
    /// syntax; declarative rules are the fallback (e.g. WebKit).
    pub fn select(caps: EngineCapabilities, accepted: &[RuleFormat]) -> Result<Self, Error> {
        if caps.per_request_blocking && accepted.contains(&RuleFormat::PerRequestMatcher) {
            return Ok(Self::PerRequest);
        }
        if caps.declarative_rules
            && let Some(fmt) = accepted
                .iter()
                .copied()
                .find(|f| *f != RuleFormat::PerRequestMatcher)
        {
            return Ok(Self::Declarative(fmt));
        }
        Err(Error::NoSupportedStrategy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(per_request: bool, declarative: bool) -> EngineCapabilities {
        EngineCapabilities {
            per_request_blocking: per_request,
            declarative_rules: declarative,
            ..EngineCapabilities::default()
        }
    }

    #[test]
    fn prefers_per_request_when_available() {
        let s = BlockingStrategy::select(
            caps(true, true),
            &[
                RuleFormat::WebKitContentRules,
                RuleFormat::PerRequestMatcher,
            ],
        );
        assert_eq!(s, Ok(BlockingStrategy::PerRequest));
    }

    #[test]
    fn declarative_only_engine_uses_first_declarative_format() {
        let s = BlockingStrategy::select(caps(false, true), &[RuleFormat::WebKitContentRules]);
        assert_eq!(
            s,
            Ok(BlockingStrategy::Declarative(
                RuleFormat::WebKitContentRules
            ))
        );
    }

    #[test]
    fn per_request_capability_without_matching_format_falls_back() {
        let s = BlockingStrategy::select(caps(true, true), &[RuleFormat::GeckoExtension]);
        assert_eq!(
            s,
            Ok(BlockingStrategy::Declarative(RuleFormat::GeckoExtension))
        );
    }

    #[test]
    fn declarative_capability_ignores_per_request_format() {
        let s = BlockingStrategy::select(caps(false, true), &[RuleFormat::PerRequestMatcher]);
        assert_eq!(s, Err(Error::NoSupportedStrategy));
    }

    #[test]
    fn engine_without_blocking_support_is_rejected() {
        let s = BlockingStrategy::select(caps(false, false), &[RuleFormat::WebKitContentRules]);
        assert_eq!(s, Err(Error::NoSupportedStrategy));
    }
}
