//! Shields: ad and tracker blocking for the Private Browser core.
//!
//! The filter pipeline (signed list download, parsing with `adblock-rust`,
//! one compiler module per [`pb_ports::RuleFormat`]) will live here. For now
//! the crate holds the strategy selection that decides *how* blocking is
//! delivered to an engine, based only on its capabilities.

mod error;
mod strategy;

pub use error::Error;
pub use strategy::BlockingStrategy;
