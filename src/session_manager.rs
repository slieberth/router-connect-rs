//! Bounded concurrent device jobs. Each job owns a fresh SSH transport;
//! all commands and transitions within its PTY remain strictly sequential.
use crate::{
    AuthMethod, CliTransport, CommandOptions, CommandResult, CompletionMode,
    ConnectConfig, DiscoveryOptions, EchoCapture, EchoLayout, EchoPolicy, JumpPlan,
    ModeTransitionResult, PagerOptions, PreparationOptions, PreparationReport,
    Prompt, SessionState, VendorDriver, VendorSession, validate_transition_options,
};
use anyhow::{Result, ensure};
use futures::{StreamExt, stream};
use std::{collections::HashSet, time::Duration};
use tokio::{sync::watch, time::{Instant, sleep_until}};

/// One-shot cooperative cancellation shared by the batch and its caller.
/// Dropping the handle does not cancel; call cancel() explicitly.
#[derive(Clone)]
pub struct BatchCancellation {
    signal: watch::Sender<bool>,
}

impl Default for BatchCancellation {
    fn default() -> Self {
        let (signal, _) = watch::channel(false);
        Self { signal }
    }
}

impl BatchCancellation {
    pub fn new() -> Self { Self::default() }
    pub fn cancel(&self) { self.signal.send_replace(true); }
    pub fn is_cancelled(&self) -> bool { *self.signal.borrow() }
    async fn cancelled(&self) {
        let mut receiver = self.signal.subscribe();
        // Keep the sender alive; a late subscriber sees a previous cancel.
        let _ = receiver.wait_for(|requested| *requested).await;
    }
}

/// A trusted caller supplies the driver and commands. An optional jump
/// selects a different target driver; preparation/pager apply to that target.
pub struct SessionPlan<'a> {
    pub driver: &'a dyn VendorDriver,
    pub commands: Vec<String>,
    pub discovery: DiscoveryOptions,
    pub command_options: CommandOptions,
    pub jump: Option<JumpPlan<'a>>,
    pub preparation: Option<PreparationOptions>,
    pub pager: Option<PagerOptions>,
}

impl<'a> SessionPlan<'a> {
    pub fn new(driver: &'a dyn VendorDriver, commands: Vec<String>) -> Self {
        Self {
            driver, commands, discovery: DiscoveryOptions::default(),
            command_options: CommandOptions::default(), jump: None,
            preparation: None, pager: None,
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(!self.commands.is_empty(), "session plan needs at least one command");
        self.command_options.validate()?;
        ensure!(self.command_options.mode == CompletionMode::Hybrid
            && self.command_options.echo_policy == EchoPolicy::Required,
            "batch commands require Hybrid completion and verified echo");
        ensure!(!self.discovery.quiet_period.is_zero()
            && self.discovery.timeout > self.discovery.quiet_period,
            "invalid discovery timing");
        ensure!(Instant::now().checked_add(self.discovery.timeout).is_some()
            && Instant::now().checked_add(self.command_options.timeout).is_some(),
            "session plan deadline overflow");
        if self.jump.is_some() { validate_transition_options(self.command_options)?; }
        if let Some(pager) = self.pager {
            pager.validate(self.command_options)?;
            let target = self.jump.as_ref().map_or(self.driver, |jump| jump.driver);
            ensure!(target.pager_profile().is_some(), "target has no pager profile");
        }
        // Validate every command before making a connection, not halfway
        // through a sequence. The actual engine revalidates before writes.
        for command in &self.commands {
            EchoCapture::with_limits(command, EchoPolicy::Required, EchoLayout::Bare,
                self.command_options.limits)?;
        }
        Ok(())
    }
}

/// The session budget starts when admitted to a concurrency slot, not
/// while queued. It includes connection, discovery, jump, preparation,
/// commands and return. Disconnect has an additional bounded cleanup budget.
pub struct SessionJob<'a> {
    pub id: String,
    pub connect: ConnectConfig,
    pub auth: AuthMethod,
    pub plan: SessionPlan<'a>,
    pub session_timeout: Duration,
}

impl<'a> SessionJob<'a> {
    pub fn new(id: impl Into<String>, connect: ConnectConfig, auth: AuthMethod,
        plan: SessionPlan<'a>) -> Self {
        Self { id: id.into(), connect, auth, plan, session_timeout: Duration::from_secs(60) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionPhase { Queued, Validation, Connect, Discovery, EnterContext, Preparation, Command, ReturnContext, Finished }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionOutcome { Completed, Failed(SessionPhase), DeviceRejected, Cancelled, DeadlineExceeded }

pub struct SessionCommandRecord {
    pub command: String,
    pub result: CommandResult,
    pub device_error: Option<String>,
}

/// No Debug/Display: command bodies, outputs and diagnostics may contain
/// sensitive device data. No credentials or connection config are retained.
pub struct SessionReport {
    pub id: String,
    pub outcome: SessionOutcome,
    pub phase: SessionPhase,
    pub elapsed: Duration,
    /// Last confirmed logical context, not a live transport after cleanup.
    pub prompt: Option<Prompt>,
    pub vendor: Option<&'static str>,
    pub context_depth: Option<usize>,
    /// Snapshot before disconnect. Interrupted connected work is NeedsResync.
    pub last_state: Option<SessionState>,
    pub enter: Option<ModeTransitionResult>,
    pub preparation: Option<PreparationReport>,
    pub commands: Vec<SessionCommandRecord>,
    pub leave: Option<ModeTransitionResult>,
    pub error: Option<String>,
    pub cleanup_error: Option<String>,
}

impl SessionReport {
    pub fn succeeded(&self) -> bool {
        self.outcome == SessionOutcome::Completed && self.cleanup_error.is_none()
    }

    fn new(id: String) -> Self {
        Self { id, outcome: SessionOutcome::Cancelled, phase: SessionPhase::Queued,
            elapsed: Duration::ZERO, prompt: None, vendor: None, context_depth: None,
            last_state: None, enter: None, preparation: None, commands: Vec::new(),
            leave: None, error: None, cleanup_error: None }
    }

    fn observe(&mut self, session: &VendorSession<'_>) {
        self.prompt = Some(session.prompt().clone());
        self.vendor = Some(session.vendor());
        self.context_depth = Some(session.context_depth());
        self.last_state = Some(session.state());
    }

    fn stage(&mut self, phase: SessionPhase) {
        self.phase = phase;
        // A stage may be interrupted after a write. Never retain a prior
        // Ready snapshot as evidence of safe reuse in that case.
        self.last_state = Some(SessionState::NeedsResync);
    }

    fn failure(&mut self, error: anyhow::Error) {
        self.error = Some(error.to_string());
        self.outcome = SessionOutcome::Failed(self.phase);
    }
}

/// One independent bounded batch. Futures are polled concurrently in this
/// call, not detached as Tokio tasks. Limits are per manager invocation.
pub struct SessionManager {
    max_concurrent: usize,
    cleanup_timeout: Duration,
}

impl SessionManager {
    pub fn new(max_concurrent: usize) -> Result<Self> {
        ensure!(max_concurrent > 0, "max_concurrent must be positive");
        Ok(Self { max_concurrent, cleanup_timeout: Duration::from_secs(2) })
    }

    pub fn max_concurrent(&self) -> usize { self.max_concurrent }

    /// Return one report per input in input order (including queued jobs
    /// cancelled before connecting). Reject empty/duplicate IDs before I/O.
    /// Use cooperative cancellation and await this method for cleanup and
    /// reports. Dropping the whole future cannot perform async cleanup.
    pub async fn run<'a>(&self, jobs: Vec<SessionJob<'a>>, cancellation: &BatchCancellation)
        -> Result<Vec<SessionReport>> {
        {
            let mut ids = HashSet::new();
            for job in &jobs {
                ensure!(!job.id.trim().is_empty() && ids.insert(job.id.as_str()),
                    "session job IDs must be nonempty and unique");
            }
        }
        let cleanup = self.cleanup_timeout;
        let mut reports = stream::iter(jobs.into_iter().enumerate().map(|(index, job)| async move {
            (index, run_one(job, cancellation, cleanup).await)
        })).buffer_unordered(self.max_concurrent).collect::<Vec<_>>().await;
        reports.sort_unstable_by_key(|(index, _)| *index);
        Ok(reports.into_iter().map(|(_, report)| report).collect())
    }
}

async fn run_one(job: SessionJob<'_>, cancellation: &BatchCancellation, cleanup: Duration) -> SessionReport {
    let SessionJob { id, connect, auth, plan, session_timeout } = job;
    let mut report = SessionReport::new(id);
    let started = Instant::now();
    if cancellation.is_cancelled() { return report; }
    report.phase = SessionPhase::Validation;
    let deadline = match started.checked_add(session_timeout) {
        Some(deadline) if !session_timeout.is_zero() => deadline,
        _ => {
            report.failure(anyhow::anyhow!("invalid session timeout"));
            report.elapsed = started.elapsed();
            return report;
        }
    };
    if connect.connect_timeout.is_zero() || started.checked_add(connect.connect_timeout).is_none() {
        report.failure(anyhow::anyhow!("invalid connection timeout"));
        report.elapsed = started.elapsed();
        return report;
    }
    if let Err(error) = plan.validate() {
        report.failure(error);
        report.elapsed = started.elapsed();
        return report;
    }

    report.phase = SessionPhase::Connect;
    let mut transport = tokio::select! {
        biased;
        _ = cancellation.cancelled() => {
            report.outcome = SessionOutcome::Cancelled;
            report.elapsed = started.elapsed();
            return report;
        }
        _ = sleep_until(deadline) => {
            report.outcome = SessionOutcome::DeadlineExceeded;
            report.elapsed = started.elapsed();
            return report;
        }
        connected = CliTransport::connect_with_auth(connect, auth) => match connected {
            Ok(transport) => transport,
            Err(error) => {
                report.failure(error);
                report.elapsed = started.elapsed();
                return report;
            }
        },
    };

    // The transport remains owned here when the connected future is dropped
    // by select; disconnect is attempted on every connected exit path.
    let result = tokio::select! {
        biased;
        _ = cancellation.cancelled() => Ok(SessionOutcome::Cancelled),
        _ = sleep_until(deadline) => Ok(SessionOutcome::DeadlineExceeded),
        result = run_connected(&mut transport, plan, &mut report) => result,
    };
    match result {
        Ok(outcome) => {
            report.outcome = outcome;
            if matches!(outcome, SessionOutcome::Cancelled | SessionOutcome::DeadlineExceeded) {
                report.last_state = Some(SessionState::NeedsResync);
            }
        }
        Err(error) => report.failure(error),
    }
    if let Err(error) = transport.disconnect(cleanup).await {
        report.cleanup_error = Some(error.to_string());
    }
    report.elapsed = started.elapsed();
    report
}

async fn run_connected(transport: &mut CliTransport, plan: SessionPlan<'_>, report: &mut SessionReport)
    -> Result<SessionOutcome> {
    let SessionPlan { driver, commands, discovery, command_options, jump, preparation, pager } = plan;
    report.stage(SessionPhase::Discovery);
    let mut session = VendorSession::discover(transport, driver, discovery).await?;
    report.observe(&session);
    let jumped = jump.is_some();
    if let Some(plan) = jump {
        report.stage(SessionPhase::EnterContext);
        let entered = session.enter_context(plan, command_options).await?;
        let confirmed = entered.confirmed();
        report.enter = Some(entered);
        report.observe(&session);
        ensure!(confirmed, "jump context not confirmed");
    }
    if let Some(settings) = preparation {
        report.stage(SessionPhase::Preparation);
        let result = session.prepare(settings, command_options).await?;
        let accepted = result.accepted();
        report.preparation = Some(result);
        report.observe(&session);
        ensure!(accepted, "vendor preparation failed");
    }
    for command in commands {
        report.stage(SessionPhase::Command);
        let result = match pager {
            Some(pager) => session.execute_paged(&command, command_options, pager).await?,
            None => session.execute(&command, command_options).await?,
        };
        let framed = result.completed() && session.state() == SessionState::Ready;
        let reason = result.reason();
        let device_error = session.command_error(&result);
        let rejected = device_error.is_some();
        report.commands.push(SessionCommandRecord { command, result, device_error });
        report.observe(&session);
        ensure!(framed, "command framing failed: {reason:?}");
        if rejected { return Ok(SessionOutcome::DeviceRejected); }
    }
    if jumped {
        report.stage(SessionPhase::ReturnContext);
        let returned = session.leave_context(command_options).await?;
        let confirmed = returned.confirmed();
        report.leave = Some(returned);
        report.observe(&session);
        ensure!(confirmed, "return context not confirmed");
    }
    report.phase = SessionPhase::Finished;
    Ok(SessionOutcome::Completed)
}
