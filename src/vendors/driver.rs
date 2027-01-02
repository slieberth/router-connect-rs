//! Vendor-aware session preparation layered on the generic command engine.
//! No automatic privilege escalation, configuration changes or pager replies.
use crate::{
    DialogPlan, DialogResult, DialogTransitionResult, CommandOptions, CommandResult, CommandSession, CompletionMode, CompletionReason,
    CliTransport, DiscoveryOptions, EchoPolicy, EchoMatchPolicy, Prompt, PromptKind, SessionState, PagerOptions, PagerProfile, CliMode, ModeTransitionPlan, ModeTransitionResult,
};
use super::{PromptProfile, context::{JumpPlan, MAX_CONTEXT_DEPTH}};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparationOptions {
    pub disable_paging: bool,
    /// Optional CLI width. SSH PTY dimensions are configured independently.
    pub terminal_width: Option<u16>,
}

impl Default for PreparationOptions {
    fn default() -> Self {
        Self { disable_paging: true, terminal_width: Some(200) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparationKind { DisablePaging, TerminalWidth }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparationStep {
    pub kind: PreparationKind,
    pub command: String,
}

impl PreparationStep {
    pub fn new(kind: PreparationKind, command: impl Into<String>) -> Self {
        Self { kind, command: command.into() }
    }
}

/// A selected vendor, not an OS inferred from a prompt. Custom drivers may
/// provide their own safe, session-local preparation commands.
pub trait VendorDriver: Send + Sync {
    fn name(&self) -> &'static str;
    fn prompt_profile(&self) -> &dyn PromptProfile;
    /// Exact echo comparison is the default for all vendors.
    fn echo_match_policy(&self) -> EchoMatchPolicy {
        EchoMatchPolicy::Exact
    }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>>;
    /// Interpret known CLI error prefixes for the short preparation responses.
    /// No match is not proof of success; actual setting read-back is separate.
    fn preparation_error(&self, output: &str) -> Option<String>;
    /// Optional conservative application-command error recognition.
    /// A missing match is not proof of device success; framing is independent.
    fn command_error(&self, _output: &str) -> Option<String> { None }
    fn pager_profile(&self) -> Option<&dyn PagerProfile> { None }
    fn supports_mode_transitions(&self) -> bool { false }
    /// Privileged entry is opt-in and separate from the existing CliMode enum.
    fn supports_privileged_mode(&self) -> bool { false }
    fn privileged_mode_transition(&self, _current: &Prompt) -> Result<ModeTransitionPlan> {
        anyhow::bail!("vendor has no verified privileged mode transition")
    }
    fn mode_transition(&self, _current: &Prompt, _target: CliMode) -> Result<ModeTransitionPlan> {
        anyhow::bail!("vendor has no verified mode transitions")
    }
}

pub(crate) fn require_exec(kind: PromptKind) -> Result<()> {
    ensure!(matches!(kind, PromptKind::NetworkUser | PromptKind::NetworkPrivileged),
        "vendor preparation requires EXEC mode, not configuration mode");
    Ok(())
}

pub(crate) fn known_error(output: &str, prefixes: &[&str]) -> Option<String> {
    output.lines().find(|line| {
        let line = line.trim_start().to_ascii_lowercase();
        prefixes.iter().any(|prefix| line.starts_with(prefix))
    }).map(str::to_owned)
}

pub(crate) fn network_error(output: &str) -> Option<String> {
    known_error(output, &[
        "% invalid", "% incomplete", "% ambiguous", "% unknown", "% unrecognized",
        "% command", "% error", "% authorization", "% access denied", "% permission",
        "error:", "permission denied", "authorization failed", "invalid input",
    ])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparationState { NotRequested, Prepared, Failed }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparationOutcome { Prepared, CommandFailed, DeviceRejected }

pub struct PreparationRecord {
    pub step: PreparationStep,
    pub result: CommandResult,
    pub device_error: Option<String>,
}

pub struct PreparationReport {
    pub outcome: PreparationOutcome,
    pub records: Vec<PreparationRecord>,
}

impl PreparationReport {
    /// Success means framed/echo-verified responses without known rejection.
    /// It does not imply a read-back of actual terminal settings.
    pub fn accepted(&self) -> bool { self.outcome == PreparationOutcome::Prepared }
}

struct SuspendedContext<'a> {
    driver: &'a dyn VendorDriver,
    prompt: Prompt,
    preparation: PreparationState,
    entered: Prompt,
    return_command: String,
}

/// One SSH PTY and a stack of confirmed vendor contexts. Preparation is
/// optional per context; once requested, failure (including cancellation) is sticky.
pub struct VendorSession<'a> {
    session: CommandSession<'a>,
    driver: &'a dyn VendorDriver,
    preparation: PreparationState,
    parents: Vec<SuspendedContext<'a>>,
}

impl<'a> VendorSession<'a> {
    pub async fn discover(
        transport: &'a mut CliTransport,
        driver: &'a dyn VendorDriver,
        options: DiscoveryOptions,
    ) -> Result<Self> {
        let mut session = CommandSession::discover(transport, driver.prompt_profile(), options).await?;
        session.set_echo_match_policy(driver.echo_match_policy());
        Ok(Self { session, driver, preparation: PreparationState::NotRequested, parents: Vec::new() })
    }

    pub fn vendor(&self) -> &'static str { self.driver.name() }
    pub fn prompt(&self) -> &Prompt { self.session.prompt() }
    pub fn preparation_state(&self) -> PreparationState { self.preparation }
    pub fn state(&self) -> SessionState {
        if self.preparation == PreparationState::Failed && self.session.state() == SessionState::Ready {
            SessionState::NeedsResync
        } else { self.session.state() }
    }

    /// Root context counts as depth 1. In a failed transition these values
    /// reflect the last confirmed logical stack, not a claim of remote state.
    pub fn context_depth(&self) -> usize { self.parents.len() + 1 }

    /// Enter a known target CLI through the same PTY. Push the old context
    /// only after echo, exact target prompt, quiet and independent probe.
    pub async fn enter_context(&mut self, plan: JumpPlan<'a>, options: CommandOptions)
        -> Result<ModeTransitionResult> {
        self.enter_context_inner(plan, options, None).await
    }

    /// Explicit password or confirmation dialogs on the existing PTY.
    /// The nested SSH client's host verification remains caller-managed.
    pub async fn enter_context_dialog(&mut self, plan: JumpPlan<'a>, options: CommandOptions,
        dialog: &DialogPlan) -> Result<DialogTransitionResult> {
        let report = self.enter_context_inner(plan, options, Some(dialog)).await?;
        Ok(DialogTransitionResult::from_transition(report, dialog))
    }

    async fn enter_context_inner(&mut self, plan: JumpPlan<'a>, options: CommandOptions,
        dialog: Option<&DialogPlan>) -> Result<ModeTransitionResult> {
        ensure!(self.state() == SessionState::Ready, "context session is not ready");
        ensure!(self.context_depth() < MAX_CONTEXT_DEPTH, "maximum context depth exceeded");
        ensure!(self.prompt().text() != plan.expected.text()
            && !self.parents.iter().any(|parent| parent.prompt.text() == plan.expected.text()),
            "jump target prompt is indistinguishable from an active or suspended context");
        let parent = SuspendedContext {
            driver: self.driver,
            prompt: self.prompt().clone(),
            preparation: self.preparation,
            entered: plan.expected.clone(),
            return_command: plan.return_command,
        };
        let report = self.session.transition_inner(
            ModeTransitionPlan { command: plan.command, expected: plan.expected },
            plan.driver.prompt_profile(), options, dialog).await?;
        if report.confirmed() {
            self.parents.push(parent);
            self.driver = plan.driver;
            self.session.set_echo_match_policy(self.driver.echo_match_policy());
            self.preparation = PreparationState::NotRequested;
        }
        Ok(report)
    }

    /// Return exactly one level. Require the exact prompt at which the
    /// current context was entered (e.g. leave configuration mode first).
    /// Never send an exit at the root or on an unconfirmed session.
    pub async fn leave_context(&mut self, options: CommandOptions) -> Result<ModeTransitionResult> {
        ensure!(self.state() == SessionState::Ready, "context session is not ready");
        let parent = self.parents.last().ok_or_else(|| anyhow::anyhow!("cannot leave root context"))?;
        ensure!(self.prompt() == &parent.entered, "restore the entry prompt before leaving context");
        let plan = ModeTransitionPlan { command: parent.return_command.clone(), expected: parent.prompt.clone() };
        let profile = parent.driver.prompt_profile();
        let report = self.session.transition(plan, profile, options).await?;
        if report.confirmed() {
            let parent = self.parents.pop().expect("checked nonempty context stack");
            self.driver = parent.driver;
            self.session.set_echo_match_policy(self.driver.echo_match_policy());
            self.preparation = parent.preparation;
        }
        Ok(report)
    }

    /// Preparation always requires echo verification plus prompt and silence,
    /// independent of the application's requested command completion policy.
    /// Each step has its own absolute timeout, inherited from command options.
    pub async fn prepare(&mut self, settings: PreparationOptions, mut options: CommandOptions) -> Result<PreparationReport> {
        ensure!(self.preparation == PreparationState::NotRequested, "preparation already attempted");
        ensure!(self.session.state() == SessionState::Ready, "session is not ready for preparation");
        self.preparation = PreparationState::Failed;
        options.mode = CompletionMode::Hybrid;
        options.echo_policy = EchoPolicy::Required;
        options.validate()?;
        // Plan and validate every step before the first preparation write.
        let plan = self.driver.preparation_plan(self.session.prompt().kind(), settings)?;
        for step in &plan {
            ensure!(!step.command.trim().is_empty() && step.command.len() <= 4096
                && !step.command.chars().any(char::is_control), "invalid preparation command");
        }
        let mut records = Vec::new();
        for step in plan {
            let result = self.session.execute(&step.command, options).await?;
            let device_error = self.driver.preparation_error(&result.output());
            let framed = result.reason() == CompletionReason::PromptAndIdle
                && result.session_state() == SessionState::Ready;
            let rejected = device_error.is_some();
            records.push(PreparationRecord { step, result, device_error });
            if !framed || rejected {
                return Ok(PreparationReport {
                    outcome: if !framed { PreparationOutcome::CommandFailed } else { PreparationOutcome::DeviceRejected },
                    records,
                });
            }
        }
        self.preparation = PreparationState::Prepared;
        Ok(PreparationReport { outcome: PreparationOutcome::Prepared, records })
    }

    /// Only inspect fully framed payloads with a confirmed final prompt.
    /// This does not mutate the command result or the session state.
    pub fn command_error(&self, result: &CommandResult) -> Option<String> {
        if result.completed() && result.prompt_matched() {
            self.driver.command_error(&result.output())
        } else {
            None
        }
    }

    /// Change to a vendor-approved CLI mode and confirm the exact new prompt.
    pub async fn transition_mode(&mut self, target: CliMode, options: CommandOptions) -> Result<ModeTransitionResult> {
        ensure!(self.preparation != PreparationState::Failed, "vendor preparation failed; reconnect before executing commands");
        let plan = self.driver.mode_transition(self.session.prompt(), target)?;
        self.session.transition(plan, self.driver.prompt_profile(), options).await
    }

    /// Explicit noninteractive privileged-mode entry with exact prompt confirmation.
    pub async fn enter_privileged(&mut self, options: CommandOptions) -> Result<ModeTransitionResult> {
        ensure!(self.preparation != PreparationState::Failed, "vendor preparation failed; reconnect before executing commands");
        let plan = self.driver.privileged_mode_transition(self.session.prompt())?;
        self.session.transition(plan, self.driver.prompt_profile(), options).await
    }

    pub async fn execute_paged(&mut self, command: &str, options: CommandOptions, pager: PagerOptions) -> Result<CommandResult> {
        ensure!(self.preparation != PreparationState::Failed, "vendor preparation failed; reconnect before executing commands");
        let profile = self.driver.pager_profile().ok_or_else(|| anyhow::anyhow!("vendor has no verified pager profile"))?;
        self.session.execute_paged(command, options, profile, pager).await
    }

    pub async fn execute_dialog(&mut self, command: &str, options: CommandOptions,
        plan: &DialogPlan) -> Result<DialogResult> {
        ensure!(self.state() == SessionState::Ready, "vendor session is not ready");
        self.session.execute_dialog(command, options, plan).await
    }

    pub async fn execute(&mut self, command: &str, options: CommandOptions) -> Result<CommandResult> {
        ensure!(self.preparation != PreparationState::Failed, "vendor preparation failed; reconnect before executing commands");
        self.session.execute(command, options).await
    }
}


impl VendorSession<'static> {
    pub(crate) async fn discover_owned(transport: CliTransport, driver: &'static dyn VendorDriver,
        options: DiscoveryOptions, cleanup: std::time::Duration) -> Result<Self> {
        let mut session = CommandSession::discover_owned(transport, driver.prompt_profile(), options, cleanup).await?;
        session.set_echo_match_policy(driver.echo_match_policy());
        Ok(Self { session, driver, preparation: PreparationState::NotRequested, parents: Vec::new() })
    }

    pub(crate) async fn check_reuse_boundary(&mut self, quiet: std::time::Duration) -> Result<()> {
        ensure!(self.state() == SessionState::Ready, "vendor session is not ready");
        self.session.check_reuse_boundary(quiet).await
    }

    pub(crate) async fn disconnect_owned(self, limit: std::time::Duration) -> Result<()> {
        self.session.disconnect_owned(limit).await
    }
}
