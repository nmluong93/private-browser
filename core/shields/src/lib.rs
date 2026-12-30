//! Shields: ad and tracker blocking for the Private Browser core.
//!
//! - [`BlockingStrategy`] decides *how* blocking reaches an engine, from its
//!   capabilities only.
//! - [`compile`] turns [`FilterList`]s into what that strategy needs: a
//!   [`Matcher`] the core asks per request, or a precompiled
//!   [`RulePayload`](pb_ports::RulePayload) for the engine (one compiler
//!   module per [`RuleFormat`](pb_ports::RuleFormat)).
//!
//! Parsing and matching use `adblock-rust` (ADR 0003). List updates are
//! accepted only as signed bundles ([`verify_bundle`], ADR 0007).

mod bundle;
mod compile;
mod cosmetic;
mod dangerous;
mod error;
mod exceptions;
mod hijack;
mod list;
mod matcher;
mod param_rules;
mod popup;
mod redirect;
mod request;
mod scriptlet;
mod shared;
mod strategy;

pub use bundle::{
    ListCategory, MAX_BUNDLE_BYTES, MAX_TRUSTED_KEYS, TrustedKeys, VerifiedBundle, bundle_body,
    bundle_signing_message, verify_bundle,
};
pub use compile::{
    Compiled, MAX_GECKO_REGEX_RULES, MAX_GECKO_RULES, MAX_WEBKIT_RULES, compile,
    with_site_exceptions,
};
pub use cosmetic::{
    MAX_COSMETIC_NAME_BYTES, MAX_COSMETIC_NAMES, MAX_PROCEDURAL_RULES, PageCosmetics,
};
pub use dangerous::{DangerousSites, MAX_DANGEROUS_SITES};
pub use error::Error;
pub use exceptions::{MAX_HOST_BYTES, MAX_SITE_EXCEPTIONS, SiteExceptions};
pub use hijack::{Overlay, Tap};
pub use list::{FilterList, MAX_LIST_BYTES, MAX_LISTS};
pub use matcher::Matcher;
pub use param_rules::{MAX_PARAM_RULES, ParamRules};
pub use redirect::Redirects;
pub use request::{Decision, MAX_URL_BYTES, RequestInfo, ResourceType};
pub use scriptlet::{
    MAX_PAGE_SCRIPT_BYTES, MAX_RESOURCE_BYTES, MAX_RESOURCES, PageScripts, Resources,
};
pub use shared::SharedMatcher;
pub use strategy::BlockingStrategy;
