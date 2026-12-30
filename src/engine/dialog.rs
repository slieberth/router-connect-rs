//! Explicit ordered in-band CLI dialogs, not SSH keyboard-interactive auth.
use crate::{CommandOptions, CommandResult, CompletionMode, CompletionReason, EchoPolicy,
    EchoStatus, ModeTransitionResult, SessionState, TransitionOutcome};
use anyhow::{Result, ensure};
use std::time::Duration;

/// An exact active terminal line and one caller-authorized response.
/// No Debug/Display implementation: responses may contain credentials.
pub struct DialogStep {
    pub(crate) prompt: String,
    pub(crate) response: String,
    secret: bool,
}

impl DialogStep {
    pub fn reply(prompt: impl Into<String>, response: impl Into<String>) -> Result<Self> {
        Self::new(prompt.into(), response.into(), false)
    }
    pub fn secret(prompt: impl Into<String>, response: impl Into<String>) -> Result<Self> {
        Self::new(prompt.into(), response.into(), true)
    }
    fn new(prompt: String, response: String, secret: bool) -> Result<Self> {
        ensure!(!prompt.trim().is_empty() && prompt.len() <= 1024
            && !prompt.chars().any(char::is_control), "invalid dialog prompt");
        ensure!(response.len() <= 4096 && !response.chars().any(char::is_control),
            "invalid single-line dialog response");
        Ok(Self { prompt, response, secret })
    }
}

/// Ordered, one-shot steps. Identical markers are deliberately not allowed:
/// a repeated challenge must never trigger automatic credential retries.
pub struct DialogPlan {
    pub(crate) steps: Vec<DialogStep>,
    pub(crate) quiet: Duration,
}

impl DialogPlan {
    pub fn new(steps: Vec<DialogStep>, quiet: Duration) -> Result<Self> {
        ensure!(!steps.is_empty() && steps.len() <= 16, "dialog requires 1 to 16 steps");
        ensure!(!quiet.is_zero(), "dialog quiet period must be positive");
        for (i, step) in steps.iter().enumerate() {
            ensure!(!steps[..i].iter().any(|s| s.prompt == step.prompt),
                "duplicate dialog prompt");
        }
        Ok(Self { steps, quiet })
    }
    pub(crate) fn validate(&self, options: CommandOptions, current: &str, target: &str) -> Result<()> {
        options.validate()?;
        ensure!(options.mode == CompletionMode::Hybrid && options.echo_policy == EchoPolicy::Required,
            "dialogs require Hybrid completion and verified echo");
        ensure!(self.quiet < options.timeout, "dialog quiet period must be shorter than timeout");
        ensure!(!self.steps.iter().any(|s| s.prompt.trim_end() == current.trim_end()
            || s.prompt.trim_end() == target.trim_end()), "dialog marker collides with CLI prompt");
        Ok(())
    }
    pub(crate) fn sensitive(&self) -> bool { self.steps.iter().any(|s| s.secret) }
}

/// Deliberately excludes all raw and normalized captures for sensitive plans.
/// Even unexpectedly echoed secrets, escape sequences and partial failure
/// streams are not returned. This is not a guarantee of memory zeroization.
#[derive(Debug)]
pub struct DialogResult {
    pub reason: CompletionReason,
    pub echo_status: EchoStatus,
    pub responses_sent: usize,
    pub expected_steps: usize,
    pub session_state: SessionState,
    pub elapsed: Duration,
    pub output: Option<String>,
}

impl DialogResult {
    pub fn completed(&self) -> bool {
        self.reason == CompletionReason::PromptAndIdle
            && self.responses_sent == self.expected_steps
            && self.session_state == SessionState::Ready
    }
    pub(crate) fn from_command(command: CommandResult, plan: &DialogPlan) -> Self {
        Self { reason: command.reason(), echo_status: command.echo_status(),
            responses_sent: command.dialog_responses(), expected_steps: plan.steps.len(),
            session_state: command.session_state(), elapsed: command.elapsed(),
            output: if plan.sensitive() { None } else { Some(command.output()) } }
    }
}

/// Only metadata from the independent prompt-confirmation phase is exposed.
#[derive(Debug)]
pub struct DialogTransitionResult {
    pub dialog: DialogResult,
    pub outcome: TransitionOutcome,
    pub session_state: SessionState,
}

impl DialogTransitionResult {
    pub fn confirmed(&self) -> bool { self.outcome == TransitionOutcome::Confirmed }
    pub(crate) fn from_transition(report: ModeTransitionResult, plan: &DialogPlan) -> Self {
        let mut dialog = DialogResult::from_command(report.command, plan);
        dialog.session_state = report.session_state;
        Self { dialog, outcome: report.outcome, session_state: report.session_state }
    }
}
