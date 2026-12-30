//! Prompt discovery and exact active-line detection.
//! A grammar match is only a candidate, not command completion evidence.
use crate::{CliTransport, ReadEvent, TerminalParser, vendors::PromptProfile};
use anyhow::{Context, Result, bail, ensure};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    ShellUser,
    ShellRoot,
    NetworkUser,
    NetworkPrivileged,
    NetworkConfiguration,
}

/// Canonical full prompt text; only trailing ASCII horizontal whitespace
/// is ignored. Never match just the delimiter or a hostname prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    text: String,
    kind: PromptKind,
}

impl Prompt {
    /// Construct a grammar-validated candidate; this is not confirmation.
    pub fn candidate(text: &str, profile: &dyn PromptProfile) -> Option<Self> {
        let text = canonical(text);
        if text.is_empty() || text.len() > 512 || text.chars().any(char::is_control) { return None; }
        let kind = profile.classify(text)?;
        Some(Self { text: text.to_owned(), kind })
    }

    pub fn text(&self) -> &str { &self.text }
    pub fn kind(&self) -> PromptKind { self.kind }

    /// Compare only the active line of the incremental terminal parser.
    /// No match while a UTF-8 scalar or control sequence is unfinished.
    pub fn matches(&self, terminal: &TerminalParser) -> bool {
        !terminal.has_pending_input()
            && canonical(&terminal.current_line()) == self.text.as_str()
    }
}

fn canonical(line: &str) -> &str { line.trim_end_matches([' ', '\t']) }

/// Vendor grammar match on the current line only. Not a confirmed prompt.
pub fn prompt_candidate(terminal: &TerminalParser, profile: &dyn PromptProfile) -> Option<Prompt> {
    if terminal.has_pending_input() { return None; }
    let line = terminal.current_line();
    let text = canonical(&line);
    // Bound prompt identities independently of the parser's output limits.
    Prompt::candidate(text, profile)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeNewline { Lf, Cr }

impl ProbeNewline {
    pub(crate) fn bytes(self) -> &'static [u8] {
        match self { Self::Lf => b"\n", Self::Cr => b"\r" }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DiscoveryOptions {
    /// Silence required after the last SSH data before accepting a candidate.
    pub quiet_period: Duration,
    /// One absolute budget for initial capture, probe write and confirmation.
    pub timeout: Duration,
    pub newline: ProbeNewline,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            quiet_period: Duration::from_millis(300),
            timeout: Duration::from_secs(10),
            newline: ProbeNewline::Lf,
        }
    }
}

/// Preserve both independently captured raw and normalized streams.
pub struct DiscoveryResult {
    pub prompt: Prompt,
    pub initial: TerminalParser,
    pub confirmation: TerminalParser,
}

/// A single current session identity. Explicitly invalidate it before
/// interactive jumps, privilege transitions or a change of prompt grammar.
#[derive(Default)]
pub struct PromptTracker {
    current: Option<Prompt>,
}

impl PromptTracker {
    pub fn new() -> Self { Self::default() }
    pub fn current(&self) -> Option<&Prompt> { self.current.as_ref() }
    pub fn invalidate(&mut self) { self.current = None; }
    pub fn detect(&self, terminal: &TerminalParser) -> bool {
        self.current.as_ref().is_some_and(|p| p.matches(terminal))
    }

    /// Discover or rediscover on an already authenticated idle CLI.
    ///
    /// The startup/transition output must still be unread. Do NOT call this
    /// on a password prompt, an in-flight command, or an unknown interactive
    /// application: the blank-line probe could have unintended effects.
    /// Consume a quiet candidate, send exactly one blank newline and require
    /// a fresh quiet candidate with identical full text and kind.
    /// On any error the old identity remains invalidated; no implicit retry.
    pub async fn discover(
        &mut self,
        transport: &mut CliTransport,
        profile: &dyn PromptProfile,
        options: DiscoveryOptions,
    ) -> Result<DiscoveryResult> {
        self.invalidate();
        ensure!(!options.quiet_period.is_zero() && options.timeout > options.quiet_period,
            "invalid prompt discovery timing");
        let deadline = Instant::now().checked_add(options.timeout)
            .context("prompt discovery deadline overflow")?;

        let (initial, candidate) = capture(transport, profile, deadline, options.quiet_period).await?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "prompt discovery deadline exceeded");
        transport.write(options.newline.bytes(), remaining).await.context("prompt probe write failed")?;
        let (confirmation, confirmed) = capture(transport, profile, deadline, options.quiet_period).await?;
        ensure!(candidate == confirmed, "prompt changed during discovery");
        self.current = Some(confirmed.clone());
        Ok(DiscoveryResult { prompt: confirmed, initial, confirmation })
    }
}

/// Independent capture epoch: no previous candidate bytes can satisfy a
/// confirmation. A candidate is only returned after a complete quiet period.
async fn capture(
    transport: &mut CliTransport,
    profile: &dyn PromptProfile,
    deadline: Instant,
    quiet: Duration,
) -> Result<(TerminalParser, Prompt)> {
    let mut parser = TerminalParser::new();
    let mut last_data: Option<Instant> = None;
    loop {
        let now = Instant::now();
        ensure!(now < deadline, "prompt discovery deadline exceeded");
        let remaining = deadline.saturating_duration_since(now);
        // No incoming data yet (or no prompt candidate): wait, but never
        // exceed the global deadline. A new data chunk resets quiet time.
        let candidate = prompt_candidate(&parser, profile);
        if let (Some(prompt), Some(last)) = (candidate, last_data) {
            let elapsed = now.saturating_duration_since(last);
            if elapsed >= quiet { return Ok((parser, prompt)); }
            match transport.read(remaining.min(quiet - elapsed)).await? {
                ReadEvent::Data(data) => { parser.push(&data)?; last_data = Some(Instant::now()); }
                ReadEvent::Timeout => {}
                ReadEvent::Closed => bail!("SSH channel closed during prompt discovery"),
                ReadEvent::ExtendedData { .. } => bail!("unexpected extended SSH data during prompt discovery"),
            }
        } else {
            match transport.read(remaining).await? {
                ReadEvent::Data(data) => { parser.push(&data)?; last_data = Some(Instant::now()); }
                ReadEvent::Timeout => {}
                ReadEvent::Closed => bail!("SSH channel closed during prompt discovery"),
                ReadEvent::ExtendedData { .. } => bail!("unexpected extended SSH data during prompt discovery"),
            }
        }
    }
}
