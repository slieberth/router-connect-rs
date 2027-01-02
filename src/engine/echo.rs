//! Per-command echo verification, independent of vendor and completion policy.
//!
//! Only the first COMPLETE normalized line in a fresh command capture can
//! be an echo. Never search arbitrary payload lines or trim the command.
//! Explicit match policies may accept a narrowly defined echo-only suffix.
//! A matching line is evidence of echo, not proof of command completion.
use crate::{CliTransport, ReadEvent, TerminalLimits, TerminalParser, TerminalError};
use anyhow::{Context, Result, bail, ensure};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EchoPolicy {
    #[default]
    Required,
    Optional,
    Disabled,
}

/// How a complete normalized echo line is compared with the exact command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EchoMatchPolicy {
    #[default]
    Exact,
    /// Accept the exact command or exactly one additional ASCII space.
    AllowSingleTrailingSpace,
}

impl EchoMatchPolicy {
    fn matches(self, received: &str, expected: &str) -> bool {
        received == expected
            || (self == Self::AllowSingleTrailingSpace
                && received.strip_prefix(expected) == Some(" "))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EchoLayout {
    /// Prompt was already consumed before the command was sent.
    #[default]
    Bare,
    /// Some devices redraw the prompt and echo on the same line.
    /// The caller explicitly supplies the exact rendered prompt prefix,
    /// including any trailing spaces. A bare echo is still accepted.
    BareOrPromptPrefix(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoStatus {
    Pending,
    Verified,
    FirstLineMismatch,
    MissingLine,
    TimedOut,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoWaitEnd {
    Resolved,
    TimedOut,
    Closed,
}

/// Owns the terminal parser for exactly one capture epoch. All received raw
/// bytes and normalized output, including any echo and final prompt, remain
/// inspectable. The derived output view strips only the verified first line.
pub struct EchoCapture {
    terminal: TerminalParser,
    command: String,
    prefixed: Option<String>,
    policy: EchoPolicy,
    status: EchoStatus,
    removed_bytes: usize,
    match_policy: EchoMatchPolicy,
}

impl EchoCapture {
    /// Construct before sending the command. Do not feed login banners,
    /// previously read prompt bytes or more than one command into this object.
    pub fn new(command: &str, policy: EchoPolicy, layout: EchoLayout) -> Result<Self> {
        Self::with_limits(command, policy, layout, TerminalLimits::default())
    }

    pub fn with_limits(command: &str, policy: EchoPolicy, layout: EchoLayout, limits: TerminalLimits) -> Result<Self> {
        Self::with_limits_and_match_policy(
            command, policy, layout, limits, EchoMatchPolicy::Exact,
        )
    }

    /// Construct a capture with an explicit echo comparison policy.
    pub fn with_limits_and_match_policy(
        command: &str,
        policy: EchoPolicy,
        layout: EchoLayout,
        limits: TerminalLimits,
        match_policy: EchoMatchPolicy,
    ) -> Result<Self> {
        // Keep capture semantics line-oriented; control characters (including
        // literal tabs, newline and CR) require an interactive API instead.
        ensure!(!command.trim().is_empty() && command.len() <= 4096
            && !command.chars().any(char::is_control), "invalid single-line echo command");

        let prefixed = match layout {
            EchoLayout::Bare => None,
            EchoLayout::BareOrPromptPrefix(prefix) => {
                ensure!(!prefix.trim().is_empty() && prefix.len() <= 1024
                    && !prefix.chars().any(char::is_control), "invalid rendered echo prompt prefix");
                Some(format!("{prefix}{command}"))
            }
        };
        Ok(Self {
            terminal: TerminalParser::with_limits(limits),
            command: command.to_owned(),
            prefixed, policy,
            status: if policy == EchoPolicy::Disabled { EchoStatus::Disabled } else { EchoStatus::Pending },
            removed_bytes: 0,
            match_policy,
        })
    }

    pub fn policy(&self) -> EchoPolicy { self.policy }
    pub fn status(&self) -> EchoStatus { self.status }
    pub fn terminal(&self) -> &TerminalParser { &self.terminal }
    pub fn raw(&self) -> &[u8] { self.terminal.raw() }

    /// Is the echo gate satisfied? This never implies command completion.
    pub fn accepted(&self) -> bool {
        match self.policy {
            EchoPolicy::Required => self.status == EchoStatus::Verified,
            EchoPolicy::Optional => self.status != EchoStatus::Pending,
            EchoPolicy::Disabled => true,
        }
    }

    /// Returns only the verified echo line, without its normalized newline.
    pub fn echo_line(&self) -> Option<&str> {
        if self.status == EchoStatus::Verified {
            self.terminal.completed_text().get(..self.removed_bytes - 1)
        } else { None }
    }

    /// Derived normalized view, not a byte-level transform. The parser and
    /// raw byte stream are never mutated by echo removal. The prompt stays.
    pub fn output(&self) -> String {
        let mut text = self.terminal.text();
        if self.removed_bytes != 0 { drop(text.drain(..self.removed_bytes)); }
        text
    }

    pub fn push(&mut self, data: &[u8]) -> std::result::Result<(), TerminalError> {
        self.terminal.push(data)?;
        self.observe();
        Ok(())
    }

    /// Finish only at end of capture. An unterminated line is never verified.
    pub fn finish(&mut self) -> std::result::Result<(), TerminalError> {
        self.terminal.finish()?;
        self.observe();
        if self.status == EchoStatus::Pending { self.status = EchoStatus::MissingLine; }
        Ok(())
    }

    /// Freeze a pending echo after the command engine's absolute deadline.
    /// Later payload is preserved, even if it matches the command.
    pub(crate) fn expire_echo(&mut self) {
        if self.status == EchoStatus::Pending { self.status = EchoStatus::TimedOut; }
    }

    fn observe(&mut self) {
        if self.status != EchoStatus::Pending { return; }
        // Completed lines are immutable. Never accept partially typed echoes,
        // substring matches or an identical command printed later by the device.
        if let Some((line, _)) = self.terminal.completed_text().split_once('\n') {
            if self.match_policy.matches(line, &self.command)
                || self.prefixed.as_deref()
                    .is_some_and(|expected| self.match_policy.matches(line, expected))
            {
                self.removed_bytes = line.len() + 1;
                self.status = EchoStatus::Verified;
            } else {
                self.status = EchoStatus::FirstLineMismatch;
            }
        }
    }

    /// Wait for the first echo decision, after the caller has sent exactly one
    /// command. All bytes from the deciding read are retained, even if they
    /// contain output and the final prompt. No automatic resend or extra probe.
    ///
    /// Timeout is absolute, not an idle interval: a partial echo cannot extend
    /// it. Timeout freezes the echo decision so later payload cannot be removed.
    /// The same capture can still receive diagnostic output afterwards.
    pub async fn wait_for_echo(&mut self, transport: &mut CliTransport, timeout: Duration) -> Result<EchoWaitEnd> {
        if self.status == EchoStatus::TimedOut { return Ok(EchoWaitEnd::TimedOut); }
        if self.status != EchoStatus::Pending { return Ok(EchoWaitEnd::Resolved); }
        let deadline = Instant::now().checked_add(timeout).context("echo deadline overflow")?;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.status = EchoStatus::TimedOut;
                return Ok(EchoWaitEnd::TimedOut);
            }
            match transport.read(remaining).await? {
                ReadEvent::Data(data) => {
                    self.push(&data)?;
                    if self.status != EchoStatus::Pending { return Ok(EchoWaitEnd::Resolved); }
                }
                ReadEvent::Timeout => {
                    self.status = EchoStatus::TimedOut;
                    return Ok(EchoWaitEnd::TimedOut);
                }
                ReadEvent::Closed => {
                    self.finish()?;
                    return Ok(EchoWaitEnd::Closed);
                }
                ReadEvent::ExtendedData { .. } => bail!("unexpected extended SSH data during echo verification"),
            }
        }
    }
}
