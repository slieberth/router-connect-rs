use anyhow::{Result, bail, ensure};
use clap::{Parser, ValueEnum};
use router_connect_rs::{AuthMethod, CliTransport, ConnectConfig, ReadEvent,
    DiscoveryOptions, ProbeNewline, PromptTracker, EchoCapture, EchoLayout, EchoPolicy, EchoWaitEnd,
    CommandOptions, CompletionMode, VendorSession, VendorDriver, PreparationOptions, PagerOptions, CliMode, ModeTransitionResult, validate_transition_options, JumpPlan,
    vendors::{PromptProfile, linux::LinuxDriver, network_cli::GenericNetworkDriver,
        junos::JunosDriver, eos::EosDriver, ios::IosDriver, frr::FrrDriver, sonic::SonicDriver,
        zebra_rs::ZebraRsDriver}};
use std::{path::PathBuf, time::Duration};
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PromptDriver { Linux, NetworkCli, Junos, Eos, Ios, Frr, Sonic,
    #[value(name = "zebra-rs")]
    ZebraRs,
}

impl PromptDriver {
    fn profile(self) -> &'static dyn PromptProfile {
        self.vendor().prompt_profile()
    }

    fn vendor(self) -> &'static dyn VendorDriver {
        match self {
            Self::Linux => &LinuxDriver,
            Self::NetworkCli => &GenericNetworkDriver,
            Self::Junos => &JunosDriver,
            Self::Eos => &EosDriver,
            Self::Ios => &IosDriver,
            Self::Frr => &FrrDriver,
            Self::Sonic => &SonicDriver,
            Self::ZebraRs => &ZebraRsDriver,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum EchoPolicyArg { Required, Optional, Disabled }

impl From<EchoPolicyArg> for EchoPolicy {
    fn from(value: EchoPolicyArg) -> Self {
        match value {
            EchoPolicyArg::Required => Self::Required,
            EchoPolicyArg::Optional => Self::Optional,
            EchoPolicyArg::Disabled => Self::Disabled,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum CompletionArg { Prompt, Timing, Hybrid }

impl From<CompletionArg> for CompletionMode {
    fn from(value: CompletionArg) -> Self {
        match value {
            CompletionArg::Prompt => Self::Prompt,
            CompletionArg::Timing => Self::Timing,
            CompletionArg::Hybrid => Self::Hybrid,
        }
    }
}

#[derive(Parser)]
#[command(version, about = "Asynchronous SSH CLI command engine and diagnostics",
    group(clap::ArgGroup::new("echo_mode").args(["verify_echo", "execute"])))]
struct Args {
    #[arg(long)]
    host: String,
    #[arg(long, default_value_t = 22)]
    port: u16,
    #[arg(long)]
    username: String,
    /// Verified host key fingerprint; repeat for each trusted key.
    #[arg(long, required = true)]
    fingerprint: Vec<String>,
    /// SSH private key file. Omit to use password authentication.
    #[arg(long, value_name = "FILE")]
    key: Option<PathBuf>,
    /// Prompt securely for the private key passphrase (not the SSH password).
    #[arg(long, requires = "key")]
    key_passphrase: bool,

    /// Use SSH keyboard-interactive password authentication.
    #[arg(long, conflicts_with_all = ["key", "key_passphrase"])]
    keyboard_interactive: bool,
    #[arg(long)]
    command: Option<String>,
    /// Confirm an idle shell prompt using an explicit profile and blank-line probe.
    #[arg(long, value_enum, conflicts_with = "command")]
    discover_prompt: Option<PromptDriver>,
    /// Discover a prompt, execute one command, and verify/remove its echo.
    #[arg(long, value_enum, requires = "command", conflicts_with = "discover_prompt")]
    verify_echo: Option<PromptDriver>,
    /// Fail the process on a driver-recognized device CLI error after safe cleanup.
    #[arg(long, requires = "execute")]
    strict_device_errors: bool,
    /// Execute a command with the selected prompt profile and completion policy.
    #[arg(long, value_enum, requires = "command", conflicts_with = "discover_prompt")]
    execute: Option<PromptDriver>,
    /// Trusted single-line command entering a preauthorized nested CLI.
    #[arg(long, requires_all = ["execute", "jump_vendor", "jump_prompt", "jump_return_command"])]
    jump_command: Option<String>,
    /// Vendor profile of the target; --execute selects the outer CLI.
    #[arg(long, value_enum, requires = "jump_command")]
    jump_vendor: Option<PromptDriver>,
    /// Exact expected target prompt (not a regex or suffix).
    #[arg(long, requires = "jump_command")]
    jump_prompt: Option<String>,
    /// Trusted command to return to the exact outer prompt.
    #[arg(long, requires = "jump_command")]
    jump_return_command: Option<String>,
    /// Run explicitly selected vendor's session-local preparation before the command.
    #[arg(long, requires = "execute")]
    prepare: bool,
    /// Do not issue paging-disable commands during preparation.
    #[arg(long, requires = "prepare")]
    skip_paging: bool,
    /// Do not issue CLI-width commands during preparation (PTY width unchanged).
    #[arg(long, requires = "prepare")]
    skip_cli_width: bool,
    /// Enter the vendor's configuration mode before the application command.
    #[arg(long, requires = "execute")]
    enter_config: bool,
    /// Explicitly return to operational mode after a safely framed command.
    #[arg(long, requires = "enter_config")]
    exit_config: bool,

    /// Enter privileged EXEC mode before execution.
    #[arg(long, requires = "execute")]
    enable: bool,
    /// Opt in to the selected vendor's verified pager protocol (Zebra-RS vt100).
    #[arg(long, requires = "execute")]
    pager: bool,
    /// Maximum number of pager space responses (default: 32).
    #[arg(long, requires = "pager")]
    pager_max_advances: Option<u32>,
    /// Quiet interval before sending a pager response, in ms (default: 300).
    #[arg(long, requires = "pager")]
    pager_quiet_ms: Option<u64>,
    /// Command completion policy (default: hybrid).
    #[arg(long, value_enum, requires = "execute")]
    completion: Option<CompletionArg>,
    /// Quiet interval for hybrid completion in ms (default: 300).
    #[arg(long, requires = "execute")]
    hybrid_quiet_ms: Option<u64>,
    /// Use CR rather than LF for discovery and the command terminator.
    #[arg(long, requires = "execute")]
    command_cr: bool,
    /// Echo policy for the opt-in echo diagnostic (default: required).
    #[arg(long, value_enum, requires = "echo_mode")]
    echo_policy: Option<EchoPolicyArg>,
    /// Additionally accept the exact confirmed rendered prompt before the echo.
    #[arg(long, requires = "echo_mode")]
    echo_with_prompt: bool,
    /// Absolute echo wait budget in ms (default: 3000).
    #[arg(long, requires = "echo_mode")]
    echo_timeout_ms: Option<u64>,

    /// Required quiet interval for each discovery capture (milliseconds).
    #[arg(long, default_value_t = 300)]
    prompt_quiet_ms: u64,
    /// Send CR instead of LF for the blank-line prompt probe.
    #[arg(long, requires = "discover_prompt")]
    prompt_probe_cr: bool,
    #[arg(long, default_value_t = 30)]
    timeout: u64,
    #[arg(long, default_value_t = 2000)]
    idle_ms: u64,
    #[arg(long, default_value = "vt100")]
    terminal: String,
    #[arg(long, default_value_t = 200)]
    columns: u32,
    #[arg(long, default_value_t = 80)]
    rows: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum End { Idle, Closed }

/// Diagnostic only. Silence is not proof of command completion.
async fn collect(cli: &mut CliTransport, overall: Duration, idle: Duration)
    -> Result<(Vec<u8>, End)> {
    let deadline = Instant::now().checked_add(overall).ok_or_else(|| anyhow::anyhow!("read deadline overflow"))?;
    let mut buffer = Vec::new();
    let mut saw_data = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "overall read timeout");
        let wait = if saw_data { idle.min(remaining) } else { remaining };
        match cli.read(wait).await? {
            ReadEvent::Data(data) | ReadEvent::ExtendedData { data, .. } => {
                if data.is_empty() { continue; }
                ensure!(buffer.len().saturating_add(data.len()) <= 8 * 1024 * 1024,
                        "diagnostic output exceeds 8 MiB");
                buffer.extend(data);
                saw_data = true;
            }
            ReadEvent::Closed => return Ok((buffer, End::Closed)),
            ReadEvent::Timeout if saw_data && wait == idle => return Ok((buffer, End::Idle)),
            ReadEvent::Timeout => bail!("read deadline reached before idle interval completed"),
        }
    }
}

/// Diagnostic tail collection, not a command completion engine. Reuse the
/// exact capture that resolved the echo, including any coalesced payload.
async fn collect_echo_tail(cli: &mut CliTransport, capture: &mut EchoCapture,
    deadline: Instant, idle: Duration) -> Result<End> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "overall read timeout");
        let saw_data = !capture.raw().is_empty();
        let wait = if saw_data { idle.min(remaining) } else { remaining };
        match cli.read(wait).await? {
            ReadEvent::Data(data) => capture.push(&data)?,
            ReadEvent::ExtendedData { .. } => bail!("unexpected extended SSH data during echo diagnostic"),
            ReadEvent::Closed => return Ok(End::Closed),
            ReadEvent::Timeout if saw_data && wait == idle => return Ok(End::Idle),
            ReadEvent::Timeout => bail!("read deadline reached before idle interval completed"),
        }
    }
}

// Do not execute escape sequences received from a remote host in the local terminal.
fn visible(data: &[u8]) -> String {
    String::from_utf8_lossy(data).chars().map(|ch| match ch {
        '\n' | '\t' => ch.to_string(),
        c if c.is_control() => c.escape_default().to_string(),
        c => c.to_string(),
    }).collect()
}

fn print_transition(report: &ModeTransitionResult) {
    println!("Mode transition: {} -> {}", visible(report.previous.text().as_bytes()), visible(report.expected.text().as_bytes()));
    println!("Mode transition outcome: {:?}", report.outcome);
    println!("Mode transition command completion: {:?}", report.command.reason());
    println!("Mode transition session state: {:?}", report.session_state);
    if report.confirmed() {
        println!("Mode transition confirmed prompt: {}", visible(report.expected.text().as_bytes()));
        println!("Mode transition confirmed kind: {:?}", report.expected.kind());
    }
    if let Some(error) = report.error.as_deref().or_else(|| report.command.error()) {
        eprintln!("Mode transition error: {}", visible(error.as_bytes()));
    }
    if !report.confirmed() {
        eprintln!("Mode transition partial payload: {}", visible(report.command.output().as_bytes()));
    }
}

fn print_context_transition(report: &ModeTransitionResult, session: &VendorSession<'_>) {
    println!("Context transition: {} -> {}", visible(report.previous.text().as_bytes()), visible(report.expected.text().as_bytes()));
    println!("Context transition outcome: {:?}", report.outcome);
    println!("Context transition completion: {:?}", report.command.reason());
    println!("Context session state: {:?}", session.state());
    println!("Context depth: {}", session.context_depth());
    if report.confirmed() {
        println!("Active vendor: {}", session.vendor());
        println!("Confirmed context prompt: {}", visible(session.prompt().text().as_bytes()));
    }
    if let Some(error) = report.error.as_deref().or_else(|| report.command.error()) {
        eprintln!("Context transition error: {}", visible(error.as_bytes()));
    }
    if !report.confirmed() {
        eprintln!("Context transition partial payload: {}", visible(report.command.output().as_bytes()));
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    ensure!(args.timeout > 0 && args.idle_ms > 0 && args.columns > 0 && args.rows > 0,
            "timeout, idle and terminal dimensions must be positive");
    if let Some(command) = &args.command {
        ensure!(!command.contains('\r') && !command.contains('\n'),
                "phase 1 accepts one command without a line break");
    }
    let limit = Duration::from_secs(args.timeout);
    let idle = Duration::from_millis(args.idle_ms);
    if args.discover_prompt.is_none() && args.execute.is_none() {
        ensure!(idle < limit, "idle timeout must be shorter than overall timeout");
    }
    let prompt_quiet = Duration::from_millis(args.prompt_quiet_ms);
    if args.discover_prompt.is_some() || args.verify_echo.is_some() || args.execute.is_some() {
        ensure!(!prompt_quiet.is_zero() && prompt_quiet < limit,
            "prompt quiet period must be positive and shorter than timeout");
    }
    let echo_timeout = Duration::from_millis(args.echo_timeout_ms.unwrap_or(3000));
    if args.verify_echo.is_some() || args.execute.is_some() {
        ensure!(!echo_timeout.is_zero(), "echo timeout must be positive");
        // Validate the command before opening the connection or sending a probe.
        EchoCapture::new(args.command.as_deref().expect("clap requires command"),
            args.echo_policy.unwrap_or(EchoPolicyArg::Required).into(), EchoLayout::Bare)?;
    }
    let command_options = CommandOptions {
        mode: args.completion.unwrap_or(CompletionArg::Hybrid).into(),
        timeout: limit,
        echo_timeout,
        idle_timeout: idle,
        prompt_quiet: Duration::from_millis(args.hybrid_quiet_ms.unwrap_or(300)),
        echo_policy: args.echo_policy.unwrap_or(EchoPolicyArg::Required).into(),
        accept_prompt_prefix: args.echo_with_prompt,
        newline: if args.command_cr { ProbeNewline::Cr } else { ProbeNewline::Lf },
        ..Default::default()
    };
    if args.execute.is_some() { command_options.validate()?; }
    let jump = if let Some(command) = args.jump_command.as_deref() {
        validate_transition_options(command_options)?;
        ensure!(!args.enter_config || args.exit_config, "jump requires exit-config when entering configuration mode");
        Some(JumpPlan::new(command, args.jump_vendor.expect("clap requires jump vendor").vendor(),
            args.jump_prompt.as_deref().expect("clap requires jump prompt"),
            args.jump_return_command.as_deref().expect("clap requires jump return command"))?)
    } else { None };
    let active_driver = args.jump_vendor.or(args.execute);
    if args.enter_config {
        ensure!(active_driver.is_some_and(|driver| driver.vendor().supports_mode_transitions()),
            "vendor has no verified mode transitions");
        validate_transition_options(command_options)?;
    }
    if args.enable {
        ensure!(active_driver.is_some_and(|driver| driver.vendor().supports_privileged_mode()),
            "vendor has no verified privileged mode transition");
        validate_transition_options(command_options)?;
    }
    let pager_options = if args.pager {
        ensure!(active_driver.is_some_and(|driver| driver.vendor().pager_profile().is_some()),
            "vendor has no verified pager profile");
        ensure!(args.terminal == "vt100", "verified Zebra-RS pager profile requires terminal vt100");
        let pager = PagerOptions {
            quiet_period: Duration::from_millis(args.pager_quiet_ms.unwrap_or(300)),
            max_advances: args.pager_max_advances.unwrap_or(32),
        };
        pager.validate(command_options)?;
        Some(pager)
    } else { None };
    let preparation_options = if args.prepare {
        ensure!(!matches!(active_driver, Some(PromptDriver::NetworkCli)),
            "select an explicit vendor before session preparation");
        Some(PreparationOptions {
            disable_paging: !args.skip_paging,
            terminal_width: if args.skip_cli_width { None } else {
                Some(u16::try_from(args.columns).map_err(|_| anyhow::anyhow!("preparation width exceeds u16"))?)
            },
        })
    } else { None };
    let config = ConnectConfig {
        host: args.host, port: args.port, username: args.username,
        host_fingerprints: args.fingerprint, connect_timeout: limit,
        terminal: args.terminal, columns: args.columns, rows: args.rows,
    };
    config.validate()?; // before asking for any credential
    let mut cli = if args.keyboard_interactive {
        CliTransport::connect_keyboard_interactive(
            config, rpassword::prompt_password("SSH password: ")?,
        ).await?
    } else {
        let auth = match args.key {
            Some(path) => AuthMethod::PrivateKey {
                path,
                passphrase: if args.key_passphrase {
                    Some(rpassword::prompt_password("SSH key passphrase: ")?)
                } else {
                    None
                },
            },
            None => AuthMethod::Password(rpassword::prompt_password("SSH password: ")?),
        };
        CliTransport::connect_with_auth(config, auth).await?
    };
    eprintln!("SSH authenticated; PTY and shell accepted.");

    let run: Result<()> = async {
        if let Some(driver) = args.discover_prompt {
            let mut tracker = PromptTracker::new();
            let result = tracker.discover(&mut cli, driver.profile(), DiscoveryOptions {
                quiet_period: prompt_quiet,
                timeout: limit,
                newline: if args.prompt_probe_cr { ProbeNewline::Cr } else { ProbeNewline::Lf },
            }).await?;
            println!("Discovered prompt: {}", visible(result.prompt.text().as_bytes()));
            println!("Prompt kind: {:?}", result.prompt.kind());
            println!("Confirmed by independent blank-line probe.");
            return Ok(());
        }

        if let Some(driver) = args.execute {
            let mut session = VendorSession::discover(&mut cli, driver.vendor(), DiscoveryOptions {
                quiet_period: prompt_quiet, timeout: limit, newline: command_options.newline,
            }).await?;
            println!("Discovered prompt: {}", visible(session.prompt().text().as_bytes()));
            let jumped = jump.is_some();
            if let Some(plan) = jump {
                let report = session.enter_context(plan, command_options).await?;
                print_context_transition(&report, &session);
                ensure!(report.confirmed(), "jump context not confirmed");
            }
            if args.enable
                && session.prompt().kind()
                    != router_connect_rs::PromptKind::NetworkPrivileged
            {
                let report = session.enter_privileged(command_options).await?;

                print_transition(&report);
                ensure!(report.confirmed(),
                    "enter privileged mode failed: {:?}", report.outcome);
            }

            if let Some(settings) = preparation_options {
                println!("Vendor: {}", session.vendor());
                let report = session.prepare(settings, command_options).await?;
                for record in &report.records {
                    println!("Preparation command: {} => {:?}", record.step.command, record.result.reason());
                    if let Some(error) = &record.device_error {
                        eprintln!("Preparation device rejection: {}", visible(error.as_bytes()));
                    }
                    if let Some(error) = record.result.error() {
                        eprintln!("Preparation engine error: {}", visible(error.as_bytes()));
                    }
                }
                println!("Preparation outcome: {:?}", report.outcome);
                println!("Preparation steps: {}", report.records.len());
                ensure!(report.accepted(), "vendor preparation failed: {:?}", report.outcome);
            }
            if args.enter_config {
                let report = session.transition_mode(CliMode::Configuration, command_options).await?;
                print_transition(&report);
                ensure!(report.confirmed(), "enter configuration mode failed: {:?}", report.outcome);
            }
            let command = args.command.as_deref().expect("clap requires command");
            let outcome = if let Some(pager) = pager_options {
                session.execute_paged(command, command_options, pager).await?
            } else {
                session.execute(command, command_options).await?
            };
            let mut exit_ok = !args.exit_config;
            if args.exit_config && outcome.completed() && session.state() == router_connect_rs::SessionState::Ready {
                let report = session.transition_mode(CliMode::Operational, command_options).await?;
                print_transition(&report);
                exit_ok = report.confirmed();
            } else if args.exit_config {
                eprintln!("Configuration exit not attempted: application command did not leave a ready session");
            }
            if pager_options.is_some() {
                println!("Pager advances: {}", outcome.pager_stats().advances);
                println!("Pager quits: {}", outcome.pager_stats().quits);
            }
            println!("Completion reason: {:?}", outcome.reason());
            println!("Echo status: {:?}", outcome.echo_status());
            println!("Final prompt matched: {}", outcome.prompt_matched());
            println!("Session state: {:?}", outcome.session_state());
            println!("Elapsed: {} ms", outcome.elapsed().as_millis());
            println!("--- command payload ({} raw bytes) ---\n{}",
                outcome.raw().len(), visible(outcome.output().as_bytes()));
            let device_error = session.command_error(&outcome);
            if let Some(error) = &device_error {
                eprintln!("Device CLI error: {}", visible(error.as_bytes()));
            }
            if let Some(error) = outcome.error() {
                eprintln!("Command engine error: {}", visible(error.as_bytes()));
            }
            if outcome.reason() == router_connect_rs::CompletionReason::Idle && !outcome.prompt_matched() {
                eprintln!("Idle-based completion without a confirmed final prompt; session must not be reused.");
            }
            ensure!(outcome.completed(), "command completion failed: {:?}", outcome.reason());
            ensure!(exit_ok, "configuration exit not confirmed");
            if jumped {
                ensure!(session.state() == router_connect_rs::SessionState::Ready,
                    "return not attempted: target context is not ready");
                let report = session.leave_context(command_options).await?;
                print_context_transition(&report, &session);
                ensure!(report.confirmed(), "return context not confirmed");
            }
            ensure!(!args.strict_device_errors || device_error.is_none(), "device CLI rejected command");
            return Ok(());
        }

        if let Some(driver) = args.verify_echo {
            let mut tracker = PromptTracker::new();
            let discovery = tracker.discover(&mut cli, driver.profile(), DiscoveryOptions {
                quiet_period: prompt_quiet, timeout: limit, newline: ProbeNewline::Lf,
            }).await?;
            let command = args.command.as_deref().expect("clap requires command");
            let policy = args.echo_policy.unwrap_or(EchoPolicyArg::Required).into();
            let layout = if args.echo_with_prompt {
                EchoLayout::BareOrPromptPrefix(discovery.confirmation.current_line())
            } else { EchoLayout::Bare };
            let mut capture = EchoCapture::with_limits_and_match_policy(
                command, policy, layout, Default::default(),
                driver.vendor().echo_match_policy(),
            )?;
            let deadline = Instant::now().checked_add(limit).ok_or_else(|| anyhow::anyhow!("command deadline overflow"))?;
            cli.write(format!("{command}\n").as_bytes(), limit).await?;
            let wait = capture.wait_for_echo(&mut cli,
                echo_timeout.min(deadline.saturating_duration_since(Instant::now()))).await?;

            // A required echo failure is fail-closed. It never triggers a
            // resend or continuation of a possibly desynchronized session.
            let end = if wait == EchoWaitEnd::Closed {
                "Closed".to_owned()
            } else if !capture.accepted() {
                "EchoRejected".to_owned()
            } else {
                format!("{:?}", collect_echo_tail(&mut cli, &mut capture, deadline, idle).await?)
            };
            capture.finish()?;
            println!("Discovered prompt: {}", visible(discovery.prompt.text().as_bytes()));
            println!("Echo status: {:?}", capture.status());
            println!("--- normalized command stream ({end}, {} raw bytes) ---\n{}",
                capture.raw().len(), visible(capture.output().as_bytes()));
            eprintln!("Echo diagnostic only; final command completion is not validated.");
            ensure!(capture.accepted(), "required command echo not verified");
            return Ok(());
        }

        let (initial, end) = collect(&mut cli, limit, idle).await?;
        println!("--- initial stream ({end:?}, {} bytes) ---\n{}", initial.len(), visible(&initial));
        ensure!(end == End::Idle, "shell closed before the test command");
        if let Some(command) = args.command {
            let wire = format!("{command}\n");
            cli.write(wire.as_bytes(), limit).await?;
            let (output, end) = collect(&mut cli, limit, idle).await?;
            println!("--- command stream ({end:?}, {} bytes) ---\n{}", output.len(), visible(&output));
            eprintln!("Raw diagnostic result; prompt and command echo are not validated.");
        }
        Ok(())
    }.await;
    let cleanup = cli.disconnect(limit).await;
    run?;
    cleanup?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Args, visible};
    use clap::Parser;

    const BASE: &[&str] = &["router-connect", "--host", "localhost",
        "--username", "tester", "--fingerprint", "SHA256:fixture"];

    #[test]
    fn password_is_default() {
        let args = Args::try_parse_from(BASE.iter().copied()).unwrap();
        assert!(args.key.is_none());
        assert!(!args.key_passphrase);
    }

    #[test]
    fn key_with_optional_passphrase_prompt() {
        for prompt in [false, true] {
            let mut argv = BASE.to_vec();
            argv.extend(["--key", "/tmp/test-key"]);
            if prompt { argv.push("--key-passphrase"); }
            let args = Args::try_parse_from(argv).unwrap();
            assert_eq!(args.key.unwrap(), std::path::PathBuf::from("/tmp/test-key"));
            assert_eq!(args.key_passphrase, prompt);
        }
    }

    #[test]
    fn passphrase_prompt_requires_key() {
        let mut argv = BASE.to_vec();
        argv.push("--key-passphrase");
        assert!(Args::try_parse_from(argv).is_err());
    }

    #[test]
    fn prompt_discovery_is_opt_in_and_conflicts_with_command() {
        assert!(Args::try_parse_from(BASE.iter().copied()).unwrap().discover_prompt.is_none());
        let mut argv = BASE.to_vec();
        argv.extend(["--discover-prompt", "network-cli", "--prompt-probe-cr"]);
        assert!(Args::try_parse_from(argv.iter().copied()).is_ok());
        argv.extend(["--command", "show version"]);
        assert!(Args::try_parse_from(argv).is_err());
    }

    #[test]
    fn echo_diagnostic_requires_command_and_is_opt_in() {
        assert!(Args::try_parse_from(BASE.iter().copied()).unwrap().verify_echo.is_none());
        let mut argv = BASE.to_vec();
        argv.extend(["--verify-echo", "linux"]);
        assert!(Args::try_parse_from(argv.iter().copied()).is_err());
        argv.extend(["--command", "whoami", "--echo-policy", "optional"]);
        assert!(Args::try_parse_from(argv.iter().copied()).is_ok());
        argv.extend(["--discover-prompt", "linux"]);
        assert!(Args::try_parse_from(argv).is_err());
    }

    #[test]
    fn command_engine_is_opt_in_and_diagnostic_modes_are_exclusive() {
        assert!(Args::try_parse_from(BASE.iter().copied()).unwrap().execute.is_none());
        let mut argv = BASE.to_vec();
        argv.extend(["--execute", "linux", "--completion", "hybrid"]);
        assert!(Args::try_parse_from(argv.iter().copied()).is_err());
        argv.extend(["--command", "whoami", "--echo-policy", "optional"]);
        assert!(Args::try_parse_from(argv.iter().copied()).is_ok());
        argv.extend(["--verify-echo", "linux"]);
        assert!(Args::try_parse_from(argv).is_err());
    }

    #[test]
    fn vendor_preparation_is_explicit_and_requires_execution() {
        let mut argv = BASE.to_vec();
        argv.push("--prepare");
        assert!(Args::try_parse_from(argv.iter().copied()).is_err());
        argv.extend(["--execute", "eos", "--command", "show version", "--columns", "200"]);
        let args = Args::try_parse_from(argv.iter().copied()).unwrap();
        assert!(args.prepare);
        assert!(matches!(args.execute, Some(super::PromptDriver::Eos)));
        let mut argv = BASE.to_vec();
        argv.extend(["--execute", "junos", "--command", "show version"]);
        assert!(!Args::try_parse_from(argv).unwrap().prepare);
    }

    #[test]
    fn escapes_terminal_control_sequences() {
        assert_eq!(visible(b"abc\x1b[31m\r\n"), "abc\\u{1b}[31m\\r\n");
    }
}
