//! Vendor-specific prompt grammar, independent of transport and timing.
pub mod linux;
pub mod network_cli;
pub mod junos;
pub mod driver;
pub mod context;
pub use context::{JumpPlan, MAX_CONTEXT_DEPTH};
pub mod eos;
pub mod ios;
pub mod frr;
pub mod sonic;
pub mod zebra_rs;

pub use driver::{VendorDriver, VendorSession, PreparationOptions, PreparationKind,
    PreparationStep, PreparationState, PreparationOutcome, PreparationRecord, PreparationReport};

use crate::engine::prompt::PromptKind;

/// A conservative grammar for a normalized single prompt line.
/// Custom devices can provide their own implementation. This does not
/// authenticate a device or identify its OS from the prompt.
pub trait PromptProfile: Send + Sync {
    fn classify(&self, line: &str) -> Option<PromptKind>;
}

pub(crate) fn identifier(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
