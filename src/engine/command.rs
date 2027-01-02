//! Asynchronous one-command-at-a-time completion engine.
//!
//! The transport remains exclusively borrowed by an authenticated session.
//! Completion describes stream framing, not the remote command's exit code.
use crate::{
    CliTransport, ReadEvent, TerminalLimits, TerminalParser, EchoCapture, EchoLayout,
    EchoPolicy, EchoMatchPolicy, EchoStatus, Prompt, PromptTracker, DiscoveryOptions, ProbeNewline,
    vendors::PromptProfile, PagerAction, PagerOptions, PagerProfile, PagerStats,
    ModeTransitionPlan, ModeTransitionResult, TransitionOutcome, validate_transition_options, prompt_candidate,
    DialogPlan, DialogResult,
};
use anyhow::{Context, Result, ensure};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionMode {
    /// Immediate exact learned active-line match after the echo gate.
    Prompt,
    /// Silence after at least one nonempty received SSH data event.
    Timing,
    /// Exact learned active-line match AND continuous quiet period.
    #[default]
    Hybrid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionReason {
    PromptMatched,
    Idle,
    PromptAndIdle,
    DeadlineExceeded,
    EchoRejected,
    ChannelClosed,
    TransportError,
    CaptureError,
    PagerLimitExceeded,
    TransitionRejected,
    DialogIncomplete,
    DialogUnexpected,
}

impl CompletionReason {
    pub fn completed(self) -> bool {
        matches!(self, Self::PromptMatched | Self::Idle | Self::PromptAndIdle)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Ready,
    NeedsResync,
    Closed,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandOptions {
    pub mode: CompletionMode,
    /// Absolute command budget, including the write and echo phase.
    pub timeout: Duration,
    /// Absolute echo budget after the write; capped by the command deadline.
    pub echo_timeout: Duration,
    /// Timing-only silence window.
    pub idle_timeout: Duration,
    /// Hybrid-mode silence window after the latest received bytes.
    pub prompt_quiet: Duration,
    pub echo_policy: EchoPolicy,
    pub accept_prompt_prefix: bool,
    pub newline: ProbeNewline,
    pub limits: TerminalLimits,
}

impl Default for CommandOptions {
    fn default() -> Self {
        Self {
            mode: CompletionMode::Hybrid,
            timeout: Duration::from_secs(30),
            echo_timeout: Duration::from_secs(3),
            idle_timeout: Duration::from_secs(2),
            prompt_quiet: Duration::from_millis(300),
            echo_policy: EchoPolicy::Required,
            accept_prompt_prefix: false,
            newline: ProbeNewline::Lf,
            limits: TerminalLimits::default(),
        }
    }
}

impl CommandOptions {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.timeout.is_zero(), "command timeout must be positive");
        ensure!(Instant::now().checked_add(self.timeout).is_some(), "command deadline overflow");
        ensure!(self.limits.max_raw_bytes > 0 && self.limits.max_line_columns > 0
            && self.limits.max_text_bytes > 0, "command capture limits must be positive");
        ensure!(self.echo_policy == EchoPolicy::Disabled || !self.echo_timeout.is_zero(),
            "echo timeout must be positive");
        if self.mode == CompletionMode::Timing {
            ensure!(!self.idle_timeout.is_zero() && self.idle_timeout < self.timeout,
                "timing idle interval must be positive and shorter than command timeout");
        }
        if self.mode == CompletionMode::Hybrid {
            ensure!(!self.prompt_quiet.is_zero() && self.prompt_quiet < self.timeout,
                "hybrid quiet interval must be positive and shorter than command timeout");
        }
        Ok(())
    }
}

/// Keeps the original accepted byte stream, terminal-normalized stream,
/// echo-filtered stream, and separately derived command payload.
pub struct CommandResult {
    capture: EchoCapture,
    reason: CompletionReason,
    elapsed: Duration,
    final_prompt: Option<String>,
    prompt_matched: bool,
    session_state: SessionState,
    error: Option<String>,
    pager_stats: PagerStats,
    dialog_responses: usize,
}

impl CommandResult {
    pub fn reason(&self) -> CompletionReason { self.reason }
    pub fn completed(&self) -> bool { self.reason.completed() }
    pub fn elapsed(&self) -> Duration { self.elapsed }
    pub fn echo_status(&self) -> EchoStatus { self.capture.status() }
    pub fn echo_line(&self) -> Option<&str> { self.capture.echo_line() }
    pub fn prompt_matched(&self) -> bool { self.prompt_matched }
    pub fn final_prompt(&self) -> Option<&str> { self.final_prompt.as_deref() }
    pub fn session_state(&self) -> SessionState { self.session_state }
    pub fn error(&self) -> Option<&str> { self.error.as_deref() }
    pub fn pager_stats(&self) -> PagerStats { self.pager_stats }
    pub(crate) fn dialog_responses(&self) -> usize { self.dialog_responses }
    pub fn raw(&self) -> &[u8] { self.capture.raw() }
    pub fn terminal(&self) -> &TerminalParser { self.capture.terminal() }
    pub fn normalized(&self) -> String { self.capture.terminal().text() }
    pub fn echo_filtered(&self) -> String { self.capture.output() }

    /// Remove only the final matched active prompt on successful framing.
    /// Never trim payload whitespace or delete identical historical lines.
    /// Failed framing retains the echo-filtered partial stream unchanged.
    pub fn output(&self) -> String {
        let mut output = self.capture.output();
        if let Some(prompt) = &self.final_prompt {
            if output.ends_with(prompt.as_str()) {
                output.truncate(output.len() - prompt.len());
            }
        }
        output
    }
}

enum SessionTransport<'a> {
    Borrowed(&'a mut CliTransport),
    Owned(Box<CliTransport>),
}

impl std::ops::Deref for SessionTransport<'_> {
    type Target = CliTransport;
    fn deref(&self) -> &CliTransport {
        match self { Self::Borrowed(t) => t, Self::Owned(t) => t }
    }
}

impl std::ops::DerefMut for SessionTransport<'_> {
    fn deref_mut(&mut self) -> &mut CliTransport {
        match self { Self::Borrowed(t) => t, Self::Owned(t) => t }
    }
}

/// Single authenticated CLI context with one command in flight. A failed
/// or ambiguous capture cannot implicitly send another command. The caller
/// must explicitly establish a known-safe context again outside this engine.
pub struct CommandSession<'a> {
    transport: SessionTransport<'a>,
    prompt: Prompt,
    rendered_prompt: String,
    state: SessionState,
    echo_match_policy: EchoMatchPolicy,
}

impl<'a> CommandSession<'a> {
    /// The authenticated CLI must be idle and safe to receive a blank probe.
    /// Its initial prompt output must not already have been consumed.
    pub async fn discover(
        transport: &'a mut CliTransport,
        profile: &dyn PromptProfile,
        options: DiscoveryOptions,
    ) -> Result<Self> {
        let mut tracker = PromptTracker::new();
        let discovery = tracker.discover(transport, profile, options).await?;
        Ok(Self {
            transport: SessionTransport::Borrowed(transport),
            prompt: discovery.prompt,
            rendered_prompt: discovery.confirmation.current_line(),
            state: SessionState::Ready,
            echo_match_policy: EchoMatchPolicy::Exact,
        })
    }

    pub(crate) fn set_echo_match_policy(&mut self, policy: EchoMatchPolicy) {
        self.echo_match_policy = policy;
    }

    pub fn prompt(&self) -> &Prompt { &self.prompt }
    pub fn state(&self) -> SessionState { self.state }

    /// Passive boundary check for a stored session. Any unsolicited bytes
    /// (even a plausible prompt) invalidate reuse; do not probe or discard
    /// them and continue. Quiet is evidence of silence, not liveness.
    pub(crate) async fn check_reuse_boundary(&mut self, quiet: Duration) -> Result<()> {
        ensure!(self.state == SessionState::Ready, "command session is not ready");
        ensure!(!quiet.is_zero() && Instant::now().checked_add(quiet).is_some(),
            "invalid reuse quiet period");
        self.state = SessionState::NeedsResync;
        match self.transport.read(quiet).await? {
            ReadEvent::Timeout => { self.state = SessionState::Ready; Ok(()) }
            ReadEvent::Closed => {
                self.state = SessionState::Closed;
                anyhow::bail!("SSH channel closed before reuse")
            }
            ReadEvent::Data(_) | ReadEvent::ExtendedData { .. } =>
                anyhow::bail!("unsolicited SSH data before reuse; reconnect required"),
        }
    }

    /// Returns Err for invalid options/command/state (no command sent).
    /// Once the send is attempted, completion and I/O failures are represented
    /// as a structured result and retained capture. No implicit retries.
    pub async fn execute(&mut self, command: &str, options: CommandOptions) -> Result<CommandResult> {
        self.execute_inner(command, options, None, None, None).await
    }

    /// Opt-in pager interaction for an explicitly selected profile.
    pub async fn execute_paged(&mut self, command: &str, options: CommandOptions,
        profile: &dyn PagerProfile, pager: PagerOptions) -> Result<CommandResult> {
        pager.validate(options)?;
        self.execute_inner(command, options, Some((profile, pager)), None, None).await
    }

    /// Execute an exact ordered dialog. Sensitive plans return metadata only.
    pub async fn execute_dialog(&mut self, command: &str, options: CommandOptions,
        plan: &DialogPlan) -> Result<DialogResult> {
        plan.validate(options, self.prompt.text(), self.prompt.text())?;
        let result = self.execute_inner(command, options, None, None, Some(plan)).await?;
        Ok(DialogResult::from_command(result, plan))
    }

    /// Execute a vendor-approved, explicit transition. Do not send a blank
    /// probe on an old/unexpected prompt or while a command is still running.
    pub(crate) async fn transition(&mut self, plan: ModeTransitionPlan,
        profile: &dyn PromptProfile, options: CommandOptions) -> Result<ModeTransitionResult> {
        self.transition_inner(plan, profile, options, None).await
    }

    pub(crate) async fn transition_inner(&mut self, plan: ModeTransitionPlan,
        profile: &dyn PromptProfile, options: CommandOptions, dialog: Option<&DialogPlan>) -> Result<ModeTransitionResult> {
        validate_transition_options(options)?;
        if let Some(dialog) = dialog { dialog.validate(options, self.prompt.text(), plan.expected.text())?; }
        ensure!(self.state == SessionState::Ready, "command session is not ready");
        ensure!(plan.expected != self.prompt, "mode transition requires a different exact prompt");
        ensure!(Prompt::candidate(plan.expected.text(), profile).as_ref() == Some(&plan.expected),
            "invalid expected transition prompt");
        let previous = self.prompt.clone();
        let deadline = Instant::now().checked_add(options.timeout).context("transition deadline overflow")?;
        let command = self.execute_inner(&plan.command, options, None, Some((&plan.expected, deadline)), dialog).await?;
        let mut report = ModeTransitionResult {
            previous, expected: plan.expected, command, confirmation: None,
            outcome: TransitionOutcome::CommandFailed, session_state: self.state, error: None,
        };
        // Provisional target match does NOT enable reuse.
        if report.command.reason() != CompletionReason::PromptAndIdle {
            return Ok(report);
        }
        report.outcome = TransitionOutcome::ConfirmationFailed;
        let mut confirmation = TerminalParser::with_limits(options.limits);
        let remaining = deadline.saturating_duration_since(Instant::now());
        let probe = if remaining > options.prompt_quiet {
            self.transport.write(options.newline.bytes(), remaining).await
        } else {
            Err(anyhow::anyhow!("insufficient transition budget for confirmation"))
        };
        if let Err(e) = probe {
            report.error = Some(e.to_string());
            return Ok(report);
        }
        let mut last_data: Option<Instant> = None;
        loop {
            let now = Instant::now();
            if now >= deadline { report.error = Some("transition confirmation deadline exceeded".into()); break; }
            let mut wake_at = deadline;
            if let (Some(last), Some(candidate)) = (last_data, prompt_candidate(&confirmation, profile)) {
                let elapsed = now.saturating_duration_since(last);
                if elapsed >= options.prompt_quiet {
                    if candidate == report.expected {
                        self.prompt = candidate;
                        self.rendered_prompt = confirmation.current_line();
                        self.state = SessionState::Ready;
                        report.outcome = TransitionOutcome::Confirmed;
                    } else {
                        report.error = Some("unexpected prompt during transition confirmation".into());
                    }
                    break;
                }
                wake_at = wake_at.min(now + (options.prompt_quiet - elapsed)
                    .min(deadline.saturating_duration_since(now)));
            }
            match self.transport.read(wake_at.saturating_duration_since(Instant::now())).await {
                Ok(ReadEvent::Data(data)) if !data.is_empty() => {
                    if let Err(e) = confirmation.push(&data) { report.error = Some(e.to_string()); break; }
                    last_data = Some(Instant::now());
                }
                Ok(ReadEvent::Data(_)) | Ok(ReadEvent::Timeout) => {}
                Ok(ReadEvent::Closed) => {
                    self.state = SessionState::Closed;
                    report.error = Some("SSH channel closed during transition confirmation".into());
                    break;
                }
                Ok(ReadEvent::ExtendedData { .. }) => {
                    report.error = Some("unexpected extended SSH data during transition confirmation".into());
                    break;
                }
                Err(e) => { report.error = Some(e.to_string()); break; }
            }
        }
        report.confirmation = Some(confirmation);
        report.session_state = self.state;
        Ok(report)
    }

    async fn execute_inner(&mut self, command: &str, options: CommandOptions,
        pager: Option<(&dyn PagerProfile, PagerOptions)>, transition: Option<(&Prompt, Instant)>,
        dialog: Option<&DialogPlan>) -> Result<CommandResult> {
        ensure!(self.state == SessionState::Ready, "command session is not ready; reconnect or resynchronize explicitly");
        options.validate()?;
        let layout = if options.accept_prompt_prefix {
            EchoLayout::BareOrPromptPrefix(self.rendered_prompt.clone())
        } else { EchoLayout::Bare };
        let mut capture = EchoCapture::with_limits_and_match_policy(
            command, options.echo_policy, layout, options.limits, self.echo_match_policy,
        )?;
        let started = Instant::now();
        let deadline = match transition {
            Some((_, deadline)) => deadline,
            None => started.checked_add(options.timeout).context("command deadline overflow")?,
        };
        let expected = transition.map(|(target, _)| (*target).clone()).unwrap_or_else(|| self.prompt.clone());
        // Pessimistic state before the first await: cancellation cannot
        // accidentally make a partially sent or executed command reusable.
        self.state = SessionState::NeedsResync;
        let mut wire = command.as_bytes().to_vec();
        wire.extend_from_slice(options.newline.bytes());

        let mut pager_stats = PagerStats::default();
        // One response per newly received marker, even across read timeouts.
        let mut pager_watermark = 0usize;
        let mut dialog_watermark = 0usize;
        let mut dialog_responses = 0usize;
        let mut error = None;
        let mut reason = if let Err(e) = self.transport.write(&wire, deadline.saturating_duration_since(Instant::now())).await {
            error = Some(e.to_string());
            if Instant::now() >= deadline { CompletionReason::DeadlineExceeded }
            else { CompletionReason::TransportError }
        } else {
            // No overflow: the echo interval is capped by the valid deadline.
            let now = Instant::now();
            let echo_deadline = now + options.echo_timeout.min(deadline.saturating_duration_since(now));
            let mut last_data: Option<Instant> = None;
            loop {
                let now = Instant::now();
                if now >= deadline { break CompletionReason::DeadlineExceeded; }
                if capture.status() == EchoStatus::Pending && now >= echo_deadline {
                    capture.expire_echo();
                }
                if capture.status() != EchoStatus::Pending && !capture.accepted() {
                    break CompletionReason::EchoRejected;
                }

                let mut wake_at = deadline;
                if capture.status() == EchoStatus::Pending {
                    wake_at = wake_at.min(echo_deadline);
                }
                if capture.accepted() {
                    if let Some(last) = last_data {
                        let matched = expected.matches(capture.terminal());
                        let elapsed = now.saturating_duration_since(last);
                        // A quiet old prompt signals a rejected/no-op transition.
                        // Do not probe it or publish it as a new ready session.
                        if transition.is_some() && self.prompt.matches(capture.terminal()) {
                            if elapsed >= options.prompt_quiet {
                                error = Some("mode transition returned the previous prompt".into());
                                break CompletionReason::TransitionRejected;
                            }
                            wake_at = wake_at.min(now + (options.prompt_quiet - elapsed)
                                .min(deadline.saturating_duration_since(now)));
                        }
                        // Dialogs and pager operation are mutually exclusive.
                        // A quiet exact active line may authorize only the next
                        // explicit response, and only after fresh received bytes.
                        if let Some(plan) = dialog {
                            if matched && dialog_responses != plan.steps.len() && elapsed >= options.prompt_quiet {
                                break CompletionReason::DialogIncomplete;
                            }
                            if !matched && capture.status() == EchoStatus::Verified
                                && !capture.terminal().has_pending_input()
                                && capture.raw().len() > dialog_watermark {
                                let line = capture.terminal().current_line();
                                if let Some(index) = plan.steps.iter().position(|step| step.prompt == line) {
                                    if elapsed >= plan.quiet {
                                        if index != dialog_responses {
                                            break CompletionReason::DialogUnexpected;
                                        }
                                        dialog_watermark = capture.raw().len();
                                        let mut bytes = plan.steps[index].response.as_bytes().to_vec();
                                        bytes.extend_from_slice(options.newline.bytes());
                                        let remaining = deadline.saturating_duration_since(Instant::now());
                                        if remaining.is_zero() { break CompletionReason::DeadlineExceeded; }
                                        if self.transport.write(&bytes, remaining).await.is_err() {
                                            error = Some("dialog response write failed".into());
                                            break if Instant::now() >= deadline { CompletionReason::DeadlineExceeded }
                                                else { CompletionReason::TransportError };
                                        }
                                        dialog_responses += 1;
                                        continue;
                                    }
                                    wake_at = wake_at.min(now + (plan.quiet - elapsed)
                                        .min(deadline.saturating_duration_since(now)));
                                }
                            }
                        }
                        // Only a verified echo, a quiet exact vendor marker and
                        // new raw bytes may authorize a pager-control byte.
                        if !matched && capture.status() == EchoStatus::Verified
                            && pager_stats.quits == 0 && capture.raw().len() > pager_watermark {
                            if let Some((profile, settings)) = pager {
                                if let Some(action) = profile.action(capture.terminal()) {
                                    if elapsed >= settings.quiet_period {
                                        if action == PagerAction::Advance && pager_stats.advances >= settings.max_advances {
                                            error = Some("pager continuation limit exceeded".into());
                                            break CompletionReason::PagerLimitExceeded;
                                        }
                                        pager_watermark = capture.raw().len();
                                        // Deadline is shared with the command; never reset it.
                                        let remaining = deadline.saturating_duration_since(Instant::now());
                                        if remaining.is_zero() { break CompletionReason::DeadlineExceeded; }
                                        let bytes = [profile.response(action)];
                                        if let Err(e) = self.transport.write(&bytes, remaining).await {
                                            error = Some(e.to_string());
                                            break if Instant::now() >= deadline { CompletionReason::DeadlineExceeded }
                                                else { CompletionReason::TransportError };
                                        }
                                        match action {
                                            PagerAction::Advance => pager_stats.advances += 1,
                                            PagerAction::Quit => pager_stats.quits += 1,
                                        }
                                        continue;
                                    }
                                    wake_at = wake_at.min(now + (settings.quiet_period - elapsed)
                                        .min(deadline.saturating_duration_since(now)));
                                }
                            }
                        }
                        match options.mode {
                            CompletionMode::Prompt if matched => break CompletionReason::PromptMatched,
                            CompletionMode::Timing => {
                                if elapsed >= options.idle_timeout { break CompletionReason::Idle; }
                                wake_at = wake_at.min(now + (options.idle_timeout - elapsed)
                                    .min(deadline.saturating_duration_since(now)));
                            }
                            CompletionMode::Hybrid if matched => {
                                if elapsed >= options.prompt_quiet { break CompletionReason::PromptAndIdle; }
                                wake_at = wake_at.min(now + (options.prompt_quiet - elapsed)
                                    .min(deadline.saturating_duration_since(now)));
                            }
                            _ => {}
                        }
                    }
                }

                match self.transport.read(wake_at.saturating_duration_since(Instant::now())).await {
                    Ok(ReadEvent::Data(data)) => {
                        if data.is_empty() { continue; }
                        if let Err(e) = capture.push(&data) {
                            error = Some(e.to_string());
                            break CompletionReason::CaptureError;
                        }
                        // Every SSH byte, including terminal controls, resets quiet time.
                        last_data = Some(Instant::now());
                    }
                    Ok(ReadEvent::Timeout) => {}
                    Ok(ReadEvent::Closed) => {
                        self.state = SessionState::Closed;
                        break CompletionReason::ChannelClosed;
                    }
                    Ok(ReadEvent::ExtendedData { .. }) => {
                        error = Some("unexpected extended SSH data during command".into());
                        break CompletionReason::TransportError;
                    }
                    Err(e) => {
                        error = Some(e.to_string());
                        break CompletionReason::TransportError;
                    }
                }
            }
        };

        // Observe prompt before finish() can drop incomplete ANSI/UTF-8 state.
        let prompt_matched = expected.matches(capture.terminal());
        let matched_line = prompt_matched.then(|| capture.terminal().current_line());
        if reason != CompletionReason::CaptureError {
            if let Err(e) = capture.finish() {
                error = Some(e.to_string());
                reason = CompletionReason::CaptureError;
            }
        }
        let final_prompt = if reason.completed() { matched_line } else { None };
        // Immediate prompt mode may leave a delayed suffix in the channel.
        // Timing without a known prompt may return while a command is running.
        // Reuse only after both prompt identity and a full silence interval.
        if transition.is_none() && final_prompt.is_some() && matches!(reason, CompletionReason::PromptAndIdle | CompletionReason::Idle) {
            self.rendered_prompt = final_prompt.as_ref().unwrap().clone();
            self.state = SessionState::Ready;
        }
        Ok(CommandResult {
            capture, reason, elapsed: Instant::now().saturating_duration_since(started),
            final_prompt, prompt_matched, session_state: self.state, error, pager_stats, dialog_responses,
        })
    }
}

impl CommandSession<'static> {
    /// An owned transport avoids self-referential session/transport storage.
    /// The existing borrowed constructor remains unchanged at the API boundary.
    pub(crate) async fn discover_owned(mut transport: CliTransport,
        profile: &dyn PromptProfile, options: DiscoveryOptions, cleanup: Duration) -> Result<Self> {
        let mut tracker = PromptTracker::new();
        let discovery = match tracker.discover(&mut transport, profile, options).await {
            Ok(discovery) => discovery,
            Err(error) => {
                let _ = transport.disconnect(cleanup).await;
                return Err(error);
            }
        };
        Ok(Self {
            transport: SessionTransport::Owned(Box::new(transport)),
            prompt: discovery.prompt,
            rendered_prompt: discovery.confirmation.current_line(),
            state: SessionState::Ready,
            echo_match_policy: EchoMatchPolicy::Exact,
        })
    }

    pub(crate) async fn disconnect_owned(self, limit: Duration) -> Result<()> {
        match self.transport {
            SessionTransport::Owned(transport) => (*transport).disconnect(limit).await,
            SessionTransport::Borrowed(_) => anyhow::bail!("cannot disconnect a borrowed transport"),
        }
    }
}
