//! Opt-in, bounded pager interaction; vendor profiles own recognition.
//! No line-oriented command or command resend is used for pager responses.
use crate::{CommandOptions, CompletionMode, EchoPolicy, TerminalParser};
use anyhow::{Result, ensure};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagerAction { Advance, Quit }

/// A profile recognizes a specific pager protocol from the accepted raw
/// stream and active line, not arbitrary line suffixes or vendor guesses.
pub trait PagerProfile: Send + Sync {
    fn action(&self, terminal: &TerminalParser) -> Option<PagerAction>;
    /// A vendor-specific single control byte, not a newline-terminated command.
    fn response(&self, action: PagerAction) -> u8;
}

#[derive(Clone, Copy, Debug)]
pub struct PagerOptions {
    /// Silence after a complete pager marker before sending a response.
    pub quiet_period: Duration,
    /// Maximum number of space responses; final quit is separate, at most once.
    pub max_advances: u32,
}

impl Default for PagerOptions {
    fn default() -> Self {
        Self { quiet_period: Duration::from_millis(300), max_advances: 32 }
    }
}

impl PagerOptions {
    pub fn validate(&self, command: CommandOptions) -> Result<()> {
        ensure!(command.mode == CompletionMode::Hybrid, "pager interaction requires hybrid completion");
        ensure!(command.echo_policy == EchoPolicy::Required, "pager interaction requires verified command echo");
        ensure!(!self.quiet_period.is_zero() && self.quiet_period < command.timeout,
            "pager quiet interval must be positive and shorter than command timeout");
        ensure!((1..=1024).contains(&self.max_advances), "pager max advances must be 1..=1024");
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagerStats {
    pub advances: u32,
    pub quits: u32,
}
