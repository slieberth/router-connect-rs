//! Explicit, named persistent SSH sessions. No implicit credential cache,
//! background reconnect, shared PTY, or automatic access to another device.
use crate::{
    DialogPlan, DialogResult, DialogTransitionResult, AuthMethod, CliMode, CliTransport, CommandOptions, CompletionMode, ConnectConfig,
    DiscoveryOptions, EchoCapture, EchoLayout, EchoPolicy, JumpPlan, ModeTransitionResult,
    PagerOptions, PreparationOptions, PreparationReport, Prompt, SessionCommandRecord,
    SessionState, VendorDriver, VendorSession, validate_transition_options,
};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, time::Duration};
use tokio::{sync::{Mutex, MutexGuard}, time::Instant};

#[derive(Clone, Copy, Debug)]
pub struct RegistryOptions {
    pub max_sessions: usize,
    /// No new commands after this idle interval. Explicit reap_idle/close
    /// performs cleanup; no background task is spawned.
    pub idle_timeout: Duration,
    /// Require a passive silent window before every stored-session operation.
    pub reuse_quiet: Duration,
    pub cleanup_timeout: Duration,
}

impl Default for RegistryOptions {
    fn default() -> Self {
        Self { max_sessions: 8, idle_timeout: Duration::from_secs(300),
            reuse_quiet: Duration::from_millis(100), cleanup_timeout: Duration::from_secs(2) }
    }
}

struct Entry {
    session: VendorSession<'static>,
    last_used: Instant,
}

/// Snapshot, not proof of remote liveness. Prompt and vendor are the last
/// confirmed logical context. Expired entries cannot execute.
pub struct RegistrySnapshot {
    pub id: String,
    pub state: SessionState,
    pub vendor: &'static str,
    pub prompt: Prompt,
    pub context_depth: usize,
    pub idle: Duration,
    pub expired: bool,
}

/// Registry mutation (open/close/reap) requires exclusive registry access.
/// Operations on different IDs may run concurrently through shared access;
/// a per-entry async mutex serializes all I/O on one PTY.
pub struct SessionRegistry {
    options: RegistryOptions,
    entries: HashMap<String, Mutex<Entry>>,
}

impl SessionRegistry {
    pub fn new(options: RegistryOptions) -> Result<Self> {
        ensure!(options.max_sessions > 0, "max_sessions must be positive");
        let now = Instant::now();
        for duration in [options.idle_timeout, options.reuse_quiet, options.cleanup_timeout] {
            ensure!(!duration.is_zero() && now.checked_add(duration).is_some(), "invalid registry duration");
        }
        Ok(Self { options, entries: HashMap::new() })
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    fn validate_open(&self, id: &str, config: &ConnectConfig, discovery: DiscoveryOptions) -> Result<()> {
        ensure!(!id.trim().is_empty(), "session ID must not be empty");
        let now = Instant::now();
        config.validate()?;
        ensure!(!discovery.quiet_period.is_zero() && discovery.timeout > discovery.quiet_period
            && now.checked_add(discovery.timeout).is_some(), "invalid discovery timing");
        Ok(())
    }

    /// The caller explicitly supplies auth for this ID. Credentials are not
    /// retained for reconnect. Only publish confirmed, authenticated sessions.
    pub async fn open(&mut self, id: impl Into<String>, config: ConnectConfig, auth: AuthMethod,
        driver: &'static dyn VendorDriver, discovery: DiscoveryOptions) -> Result<()> {
        let id = id.into();
        self.validate_open(&id, &config, discovery)?;
        ensure!(!self.entries.contains_key(&id), "session ID already exists");
        ensure!(self.entries.len() < self.options.max_sessions, "registry capacity reached");
        let transport = CliTransport::connect_with_auth(config, auth).await?;
        let session = VendorSession::discover_owned(transport, driver, discovery, self.options.cleanup_timeout).await?;
        self.entries.insert(id, Mutex::new(Entry { session, last_used: Instant::now() }));
        Ok(())
    }

    async fn entry(&self, id: &str) -> Result<MutexGuard<'_, Entry>> {
        Ok(self.entries.get(id).context("unknown session ID")?.lock().await)
    }

    async fn ready(&self, id: &str) -> Result<MutexGuard<'_, Entry>> {
        let mut entry = self.entry(id).await?;
        ensure!(entry.last_used.elapsed() < self.options.idle_timeout, "session idle timeout; close or reconnect");
        ensure!(entry.session.state() == SessionState::Ready, "session not Ready; close or reconnect");
        entry.session.check_reuse_boundary(self.options.reuse_quiet).await?;
        // If a later operation is cancelled, the engine marks its state
        // pessimistically before writing. No implicit command replay.
        entry.last_used = Instant::now();
        Ok(entry)
    }

    pub async fn snapshot(&self, id: &str) -> Result<RegistrySnapshot> {
        let entry = self.entry(id).await?;
        let idle = entry.last_used.elapsed();
        Ok(RegistrySnapshot { id: id.into(), state: entry.session.state(),
            vendor: entry.session.vendor(), prompt: entry.session.prompt().clone(),
            context_depth: entry.session.context_depth(), idle,
            expired: idle >= self.options.idle_timeout })
    }

    /// Hybrid completion with verified echo is mandatory for reuse.
    /// The full CommandResult (including partial data on framing failure)
    /// is returned; a later operation cannot reuse an invalidated session.
    pub async fn execute(&self, id: &str, command: &str, options: CommandOptions,
        pager: Option<PagerOptions>) -> Result<SessionCommandRecord> {
        options.validate()?;
        ensure!(options.mode == CompletionMode::Hybrid && options.echo_policy == EchoPolicy::Required,
            "persistent sessions require Hybrid completion and verified echo");
        EchoCapture::with_limits(command, EchoPolicy::Required, EchoLayout::Bare, options.limits)?;
        if let Some(pager) = pager { pager.validate(options)?; }
        let mut entry = self.ready(id).await?;
        let result = match pager {
            Some(pager) => entry.session.execute_paged(command, options, pager).await,
            None => entry.session.execute(command, options).await,
        };
        entry.last_used = Instant::now();
        let result = result?;
        let device_error = entry.session.command_error(&result);
        Ok(SessionCommandRecord { command: command.into(), result, device_error })
    }

    /// A dialog owns the same per-session lock for its entire lifetime.
    pub async fn execute_dialog(&self, id: &str, command: &str, options: CommandOptions,
        plan: &DialogPlan) -> Result<DialogResult> {
        let mut entry = self.ready(id).await?;
        let result = entry.session.execute_dialog(command, options, plan).await;
        entry.last_used = Instant::now();
        result
    }

    pub async fn enter_context_dialog(&self, id: &str, plan: JumpPlan<'static>,
        options: CommandOptions, dialog: &DialogPlan) -> Result<DialogTransitionResult> {
        validate_transition_options(options)?;
        let mut entry = self.ready(id).await?;
        let result = entry.session.enter_context_dialog(plan, options, dialog).await;
        entry.last_used = Instant::now();
        result
    }

    /// Explicit caller-approved read-only command as a liveness check.
    /// No universal vendor command is assumed; same framing and state rules.
    pub async fn health_check(&self, id: &str, command: &str, options: CommandOptions)
        -> Result<SessionCommandRecord> {
        self.execute(id, command, options, None).await
    }

    pub async fn prepare(&self, id: &str, preparation: PreparationOptions, options: CommandOptions)
        -> Result<PreparationReport> {
        let mut entry = self.ready(id).await?;
        let result = entry.session.prepare(preparation, options).await;
        entry.last_used = Instant::now();
        result
    }

    pub async fn enter_context(&self, id: &str, plan: JumpPlan<'static>, options: CommandOptions)
        -> Result<ModeTransitionResult> {
        validate_transition_options(options)?;
        let mut entry = self.ready(id).await?;
        let result = entry.session.enter_context(plan, options).await;
        entry.last_used = Instant::now();
        result
    }

    pub async fn leave_context(&self, id: &str, options: CommandOptions) -> Result<ModeTransitionResult> {
        validate_transition_options(options)?;
        let mut entry = self.ready(id).await?;
        let result = entry.session.leave_context(options).await;
        entry.last_used = Instant::now();
        result
    }

    pub async fn transition_mode(&self, id: &str, target: CliMode, options: CommandOptions)
        -> Result<ModeTransitionResult> {
        validate_transition_options(options)?;
        let mut entry = self.ready(id).await?;
        let result = entry.session.transition_mode(target, options).await;
        entry.last_used = Instant::now();
        result
    }

    /// Remove first, then attempt bounded disconnect. Never send exit or
    /// other CLI input during close, even inside a nested context.
    pub async fn close(&mut self, id: &str) -> Result<()> {
        let entry = self.entries.remove(id).context("unknown session ID")?.into_inner();
        entry.session.disconnect_owned(self.options.cleanup_timeout).await
    }

    /// Explicit replacement only. If old cleanup or new open fails, the
    /// old entry is gone; no hidden retry, no secret cache.
    pub async fn reconnect(&mut self, id: &str, config: ConnectConfig, auth: AuthMethod,
        driver: &'static dyn VendorDriver, discovery: DiscoveryOptions) -> Result<()> {
        self.validate_open(id, &config, discovery)?;
        self.close(id).await?;
        self.open(id, config, auth, driver, discovery).await
    }

    /// Sweep expired sessions when the application requests it. No background
    /// task, no CLI writes. Results include bounded disconnect failures.
    pub async fn reap_idle(&mut self) -> Vec<(String, Result<()>)> {
        let mut ids: Vec<_> = self.entries.iter_mut()
            .filter_map(|(id, entry)| (entry.get_mut().last_used.elapsed() >= self.options.idle_timeout).then(|| id.clone()))
            .collect();
        ids.sort();
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let result = self.close(&id).await;
            results.push((id, result));
        }
        results
    }

    /// Explicit shutdown for async cleanup; Drop cannot await disconnect.
    pub async fn shutdown(&mut self) -> Vec<(String, Result<()>)> {
        let mut ids: Vec<_> = self.entries.keys().cloned().collect();
        ids.sort();
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let result = self.close(&id).await;
            results.push((id, result));
        }
        results
    }
}
