//! Explicit CLI-mode changes and separately confirmed prompt identities.
use crate::{CommandOptions, CommandResult, CompletionMode, EchoPolicy, Prompt,
    SessionState, TerminalParser};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliMode { Operational, Privileged, Configuration }

/// Vendor-provided plan. The exact target prompt is a candidate, not yet
/// confirmed. The command must be a known, noninteractive mode transition.
pub struct ModeTransitionPlan {
    pub command: String,
    pub expected: Prompt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionOutcome {
    Confirmed,
    CommandFailed,
    ConfirmationFailed,
}

/// The mode-changing command stream and the independent blank-probe capture
/// are kept separate. The command result is a snapshot BEFORE confirmation.
pub struct ModeTransitionResult {
    pub previous: Prompt,
    pub expected: Prompt,
    pub command: CommandResult,
    pub confirmation: Option<TerminalParser>,
    pub outcome: TransitionOutcome,
    pub session_state: SessionState,
    pub error: Option<String>,
}

impl ModeTransitionResult {
    pub fn confirmed(&self) -> bool { self.outcome == TransitionOutcome::Confirmed }
}

pub fn validate_transition_options(options: CommandOptions) -> Result<()> {
    options.validate()?;
    ensure!(options.mode == CompletionMode::Hybrid, "mode transition requires hybrid completion");
    ensure!(options.echo_policy == EchoPolicy::Required, "mode transition requires verified command echo");
    ensure!(options.timeout > options.prompt_quiet.saturating_mul(2),
        "mode transition timeout must allow two quiet intervals");
    Ok(())
}
