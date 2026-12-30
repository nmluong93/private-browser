//! One compiler per [`RuleFormat`]. Adding a format means adding a module
//! here and one arm in [`compile`]; nothing else in the crate changes.

mod gecko;
mod redirect_rules;
mod webkit;

use pb_ports::{RuleFormat, RulePayload};

use crate::{BlockingStrategy, Error, FilterList, Matcher, SiteExceptions};

pub use gecko::{MAX_GECKO_REGEX_RULES, MAX_GECKO_RULES};
pub(crate) use gecko::{is_cosmetic, split_options};
pub use webkit::MAX_WEBKIT_RULES;

/// Filter lists turned into what the chosen strategy needs.
#[derive(Debug)]
pub enum Compiled {
    /// The core answers each request with this matcher.
    Matcher(Matcher),
    /// Precompiled rules for the engine's [`ShieldsTarget`](pb_ports::ShieldsTarget).
    Rules(RulePayload),
}

impl Compiled {
    /// Whether these compiled rules are what `strategy` needs.
    pub fn fits(&self, strategy: BlockingStrategy) -> bool {
        match (self, strategy) {
            (Self::Matcher(_), BlockingStrategy::PerRequest) => true,
            (Self::Rules(p), BlockingStrategy::Declarative(f)) => p.format == f,
            _ => false,
        }
    }
}

/// Compile `lists` for `strategy`. Lists are consumed so their text is
/// moved into the parser, not copied.
pub fn compile(strategy: BlockingStrategy, lists: Vec<FilterList>) -> Result<Compiled, Error> {
    match strategy {
        BlockingStrategy::PerRequest => Matcher::new(lists).map(Compiled::Matcher),
        BlockingStrategy::Declarative(RuleFormat::WebKitContentRules) => {
            webkit::compile(lists).map(Compiled::Rules)
        }
        BlockingStrategy::Declarative(RuleFormat::GeckoExtension) => {
            gecko::compile(lists).map(Compiled::Rules)
        }
        BlockingStrategy::Declarative(format) => Err(Error::FormatNotImplemented(format)),
    }
}

/// Precompiled engine rules with the user's per-site exceptions added, so
/// shields are off on those sites. Per-request engines get exceptions
/// through [`SharedMatcher`](crate::SharedMatcher) instead.
pub fn with_site_exceptions(
    payload: &RulePayload,
    exceptions: &SiteExceptions,
) -> Result<RulePayload, Error> {
    match payload.format {
        RuleFormat::WebKitContentRules => Ok(RulePayload {
            format: payload.format,
            bytes: webkit::append_site_exceptions(&payload.bytes, exceptions)?,
        }),
        RuleFormat::GeckoExtension => Ok(RulePayload {
            format: payload.format,
            bytes: gecko::append_site_exceptions(&payload.bytes, exceptions)?,
        }),
        format => Err(Error::FormatNotImplemented(format)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Vec<FilterList> {
        vec![FilterList::new("||ads.example^").unwrap()]
    }

    #[test]
    fn per_request_strategy_builds_a_matcher() {
        let out = compile(BlockingStrategy::PerRequest, lists()).unwrap();
        assert!(matches!(out, Compiled::Matcher(_)));
    }

    #[test]
    fn webkit_strategy_builds_webkit_rules() {
        let out = compile(
            BlockingStrategy::Declarative(RuleFormat::WebKitContentRules),
            lists(),
        )
        .unwrap();
        let Compiled::Rules(payload) = out else {
            panic!("expected rules");
        };
        assert_eq!(payload.format, RuleFormat::WebKitContentRules);
    }

    #[test]
    fn compiled_output_is_send_so_it_can_be_built_off_the_ui_thread() {
        fn assert_send<T: Send>() {}
        assert_send::<Compiled>();
    }

    #[test]
    fn compiled_output_fits_only_its_own_strategy() {
        let webkit = BlockingStrategy::Declarative(RuleFormat::WebKitContentRules);
        let gecko = BlockingStrategy::Declarative(RuleFormat::GeckoExtension);
        let m = compile(BlockingStrategy::PerRequest, lists()).unwrap();
        let r = compile(webkit, lists()).unwrap();
        assert!(m.fits(BlockingStrategy::PerRequest));
        assert!(!m.fits(webkit));
        assert!(r.fits(webkit));
        assert!(!r.fits(gecko));
        assert!(!r.fits(BlockingStrategy::PerRequest));
    }

    #[test]
    fn gecko_strategy_builds_dnr_rules() {
        let out = compile(
            BlockingStrategy::Declarative(RuleFormat::GeckoExtension),
            lists(),
        )
        .unwrap();
        assert!(out.fits(BlockingStrategy::Declarative(RuleFormat::GeckoExtension)));
    }

    #[test]
    fn per_request_is_not_a_declarative_format() {
        let out = compile(
            BlockingStrategy::Declarative(RuleFormat::PerRequestMatcher),
            lists(),
        );
        assert_eq!(
            out.err(),
            Some(Error::FormatNotImplemented(RuleFormat::PerRequestMatcher))
        );
    }
}
