mod mock_ssh;

use router_connect_rs::{AuthMethod, CliTransport, ConnectConfig, ReadEvent};
use std::time::Duration;

fn config(server: &mock_ssh::MockServer) -> ConnectConfig {
    ConnectConfig {
        host: "127.0.0.1".into(), port: server.port(), username: "tester".into(),
        host_fingerprints: vec![server.fingerprint().into()], connect_timeout: Duration::from_secs(5),
        terminal: "vt100".into(), columns: 200, rows: 80,
    }
}

async fn read_until_prompt(cli: &mut CliTransport) -> Vec<u8> {
    let mut buffer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match cli.read(Duration::from_secs(5)).await.unwrap() {
                ReadEvent::Data(data) => buffer.extend_from_slice(&data),
                _ => panic!("expected data before mock prompt"),
            }
            if buffer.ends_with(format!("{} ", mock_ssh::PROMPT).as_bytes()) { break; }
        }
    }).await.expect("mock prompt timed out");
    buffer
}

#[tokio::test]
async fn password_authentication_over_real_ssh() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::Password(server.password().to_owned())).await.unwrap();
    read_until_prompt(&mut cli).await;
    cli.write(b"whoami\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(read_until_prompt(&mut cli).await, b"whoami\r\ntester\r\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn incorrect_password_rejected() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let result = CliTransport::connect_with_auth(config(&server), AuthMethod::Password("wrong-fixture-password".into())).await;
    assert!(matches!(result, Err(e) if e.to_string().contains("selected authentication rejected")));
    server.stop().await.unwrap();
}

#[tokio::test]
async fn public_key_authentication_over_real_ssh() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    read_until_prompt(&mut cli).await;
    cli.write(b"true\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(read_until_prompt(&mut cli).await, b"true\r\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn terminal_parser_over_real_ssh() {
    use router_connect_rs::TerminalParser;
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    read_until_prompt(&mut cli).await;
    cli.write(b"show version\n", Duration::from_secs(5)).await.unwrap();
    let mut parser = TerminalParser::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match cli.read(Duration::from_secs(5)).await.unwrap() {
                ReadEvent::Data(data) => parser.push(&data).unwrap(),
                _ => panic!("expected data before mock prompt"),
            }
            if parser.raw().ends_with(b"tester@mock:~$ ") { break; }
        }
    }).await.expect("mock prompt timed out");
    parser.finish().unwrap();
    assert_eq!(parser.text(), "show version\nMock OS 1.0\ntester@mock:~$ ");
    assert_eq!(parser.raw(), b"show version\r\nMock OS 1.0\r\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

fn discovery_options() -> router_connect_rs::DiscoveryOptions {
    router_connect_rs::DiscoveryOptions {
        quiet_period: Duration::from_millis(150),
        timeout: Duration::from_secs(5),
        ..Default::default()
    }
}

#[tokio::test]
async fn prompt_discovery_rediscovery_and_return_on_same_ssh_channel() {
    use router_connect_rs::{PromptTracker, PromptKind, TerminalParser, vendors::{linux::LinuxPrompt, network_cli::NetworkCliPrompt}};
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    let mut tracker = PromptTracker::new();
    let result = tracker.discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
    assert_eq!(result.prompt.text(), "tester@mock:~$");
    assert_eq!(result.prompt.kind(), PromptKind::ShellUser);
    assert_eq!(result.confirmation.raw(), b"\r\ntester@mock:~$ ");
    assert!(tracker.detect(&result.confirmation));

    tracker.invalidate();
    assert!(!tracker.detect(&result.confirmation));
    cli.write(b"jump mock-router\n", Duration::from_secs(5)).await.unwrap();
    let router = tracker.discover(&mut cli, &NetworkCliPrompt, discovery_options()).await.unwrap();
    assert_eq!(router.prompt.text(), "edge01#");
    assert!(router.initial.text().contains("transient#\n"));
    assert!(tracker.detect(&router.confirmation));
    assert!(!tracker.detect(&result.confirmation));
    let mut false_output = TerminalParser::new();
    false_output.push(b"edge01#\r\nmore output").unwrap();
    assert!(!tracker.detect(&false_output));

    tracker.invalidate();
    cli.write(b"exit\n", Duration::from_secs(5)).await.unwrap();
    let returned = tracker.discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
    assert_eq!(returned.prompt, result.prompt);
    assert!(!tracker.detect(&router.confirmation));
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn changed_probe_prompt_is_not_learned_and_old_identity_is_invalidated() {
    use router_connect_rs::{PromptTracker, vendors::{linux::LinuxPrompt, network_cli::NetworkCliPrompt}};
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    let mut tracker = PromptTracker::new();
    tracker.discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
    cli.write(b"jump unstable\n", Duration::from_secs(5)).await.unwrap();
    let result = tracker.discover(&mut cli, &NetworkCliPrompt, discovery_options()).await;
    assert!(matches!(result, Err(e) if e.to_string().contains("prompt changed during discovery")));
    assert!(tracker.current().is_none());
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn wrong_profile_hits_absolute_deadline() {
    use router_connect_rs::{PromptTracker, DiscoveryOptions, vendors::network_cli::NetworkCliPrompt};
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    let mut tracker = PromptTracker::new();
    let result = tracker.discover(&mut cli, &NetworkCliPrompt, DiscoveryOptions {
        quiet_period: Duration::from_millis(50), timeout: Duration::from_millis(500), ..Default::default()
    }).await;
    assert!(matches!(result, Err(e) if e.to_string().contains("deadline exceeded")));
    assert!(tracker.current().is_none());
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

async fn echo_session() -> (mock_ssh::MockServer, CliTransport, router_connect_rs::DiscoveryResult) {
    use router_connect_rs::{PromptTracker, vendors::linux::LinuxPrompt};
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    let mut tracker = PromptTracker::new();
    let discovery = tracker.discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
    (server, cli, discovery)
}

// Fixture-specific end condition only: the production command completion
// engine is deliberately not implemented by these tests.
async fn read_echo_to_mock_prompt(cli: &mut CliTransport, capture: &mut router_connect_rs::EchoCapture) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !capture.raw().ends_with(b"tester@mock:~$ ") {
            match cli.read(Duration::from_secs(5)).await.unwrap() {
                ReadEvent::Data(data) => capture.push(&data).unwrap(),
                _ => panic!("expected data before mock prompt"),
            }
        }
    }).await.expect("mock prompt timed out");
    capture.finish().unwrap();
}

#[tokio::test]
async fn echo_verification_retains_fragmented_and_coalesced_output_over_ssh() {
    use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd};
    for (command, output) in [
        ("show version", "Mock OS 1.0\ntester@mock:~$ "),
        ("echo repeated", "echo repeated\ntester@mock:~$ "),
    ] {
        let (server, mut cli, discovery) = echo_session().await;
        let mut capture = EchoCapture::new(command, EchoPolicy::Required, EchoLayout::Bare).unwrap();
        cli.write(format!("{command}\n").as_bytes(), Duration::from_secs(5)).await.unwrap();
        assert_eq!(capture.wait_for_echo(&mut cli, Duration::from_secs(2)).await.unwrap(), EchoWaitEnd::Resolved);
        assert_eq!(capture.status(), EchoStatus::Verified);
        read_echo_to_mock_prompt(&mut cli, &mut capture).await;
        assert_eq!(capture.output(), output);
        assert!(discovery.prompt.matches(capture.terminal()));
        assert!(capture.raw().starts_with(command.as_bytes()));
        cli.disconnect(Duration::from_secs(5)).await.unwrap();
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn optional_missing_echo_does_not_remove_later_matching_payload() {
    use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd};
    let (server, mut cli, _) = echo_session().await;
    let mut capture = EchoCapture::new("show noecho", EchoPolicy::Optional, EchoLayout::Bare).unwrap();
    cli.write(b"show noecho\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(capture.wait_for_echo(&mut cli, Duration::from_secs(2)).await.unwrap(), EchoWaitEnd::Resolved);
    assert_eq!(capture.status(), EchoStatus::FirstLineMismatch);
    assert!(capture.accepted());
    read_echo_to_mock_prompt(&mut cli, &mut capture).await;
    assert_eq!(capture.output(), "DATA WITHOUT ECHO\nshow noecho\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn echo_timeout_freezes_decision_even_if_late_echo_arrives() {
    use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd};
    let (server, mut cli, _) = echo_session().await;
    let mut capture = EchoCapture::new("show slowecho", EchoPolicy::Required, EchoLayout::Bare).unwrap();
    cli.write(b"show slowecho\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(capture.wait_for_echo(&mut cli, Duration::from_millis(100)).await.unwrap(), EchoWaitEnd::TimedOut);
    assert_eq!(capture.status(), EchoStatus::TimedOut);
    assert!(!capture.accepted());
    read_echo_to_mock_prompt(&mut cli, &mut capture).await;
    assert_eq!(capture.status(), EchoStatus::TimedOut);
    assert_eq!(capture.output(), "show slowecho\nSLOW OK\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn prompt_prefixed_echo_requires_exact_discovered_rendering() {
    use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd};
    let (server, mut cli, discovery) = echo_session().await;
    let mut capture = EchoCapture::new("show prefixed", EchoPolicy::Required,
        EchoLayout::BareOrPromptPrefix(discovery.confirmation.current_line())).unwrap();
    cli.write(b"show prefixed\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(capture.wait_for_echo(&mut cli, Duration::from_secs(2)).await.unwrap(), EchoWaitEnd::Resolved);
    assert_eq!(capture.status(), EchoStatus::Verified);
    assert_eq!(capture.echo_line(), Some("tester@mock:~$ show prefixed"));
    read_echo_to_mock_prompt(&mut cli, &mut capture).await;
    assert_eq!(capture.output(), "PREFIX OK\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

async fn command_transport() -> (mock_ssh::MockServer, CliTransport) {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    (server, cli)
}

fn command_options(mode: router_connect_rs::CompletionMode) -> router_connect_rs::CommandOptions {
    router_connect_rs::CommandOptions {
        mode, timeout: Duration::from_secs(4), echo_timeout: Duration::from_secs(1),
        idle_timeout: Duration::from_millis(250), prompt_quiet: Duration::from_millis(200),
        ..Default::default()
    }
}

#[tokio::test]
async fn hybrid_waits_across_long_output_gap_and_reuses_authenticated_session() {
    use router_connect_rs::{CommandSession, CompletionMode, CompletionReason, SessionState, EchoStatus, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show delayed", command_options(CompletionMode::Hybrid)).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(result.echo_status(), EchoStatus::Verified);
        assert_eq!(result.output(), "START\nEND\n");
        assert_eq!(result.final_prompt().map(str::trim_end), Some("tester@mock:~$"));
        assert_eq!(result.session_state(), SessionState::Ready);
        assert_eq!(result.raw(), b"show delayed\r\nSTART\r\nEND\r\ntester@mock:~$ ");
        assert_eq!(result.normalized(), "show delayed\nSTART\nEND\ntester@mock:~$ ");
        assert_eq!(result.echo_filtered(), "START\nEND\ntester@mock:~$ ");
        let second = session.execute("whoami", command_options(CompletionMode::Hybrid)).await.unwrap();
        assert_eq!(second.output(), "tester\n");
        assert_eq!(session.state(), SessionState::Ready);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn timing_short_idle_returns_partial_and_blocks_a_second_command() {
    use router_connect_rs::{CommandSession, CompletionMode, CompletionReason, SessionState, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show delayed", command_options(CompletionMode::Timing)).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::Idle);
        assert_eq!(result.output(), "START\n");
        assert!(!result.prompt_matched());
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("whoami", command_options(CompletionMode::Hybrid)).await.is_err());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn prompt_mode_matches_fragmented_prompt_without_idle_requirement() {
    use router_connect_rs::{CommandSession, CompletionMode, CompletionReason, SessionState, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show version", command_options(CompletionMode::Prompt)).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptMatched);
        assert_eq!(result.output(), "Mock OS 1.0\n");
        assert!(result.prompt_matched());
        // Immediate matches do not establish a quiet boundary for reuse.
        assert_eq!(session.state(), SessionState::NeedsResync);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn hybrid_preserves_transient_prompt_line_and_waits_for_real_final_prompt() {
    use router_connect_rs::{CommandSession, CompletionMode, CompletionReason, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show falseprompt", command_options(CompletionMode::Hybrid)).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(result.output(), "tester@mock:~$ \nSTILL RUNNING\n");
        assert!(result.prompt_matched());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn absolute_deadline_wins_over_continuous_output() {
    use router_connect_rs::{CommandSession, CommandOptions, CompletionMode, CompletionReason, SessionState, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let options = CommandOptions { timeout: Duration::from_millis(500), ..command_options(CompletionMode::Timing) };
        let result = session.execute("show continuous", options).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::DeadlineExceeded);
        assert!(result.output().starts_with("START\n"));
        assert!(!result.prompt_matched());
        assert_eq!(session.state(), SessionState::NeedsResync);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn missing_prompt_reaches_deadline_with_partial_result() {
    use router_connect_rs::{CommandSession, CommandOptions, CompletionMode, CompletionReason, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show neverprompt", CommandOptions {
            timeout: Duration::from_millis(500), ..command_options(CompletionMode::Hybrid)
        }).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::DeadlineExceeded);
        assert_eq!(result.output(), "PARTIAL\n");
        assert!(!result.completed());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn required_echo_timeout_rejects_even_before_completion_deadline() {
    use router_connect_rs::{CommandSession, CommandOptions, CompletionMode, CompletionReason, EchoStatus, SessionState, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show slowecho", CommandOptions {
            echo_timeout: Duration::from_millis(100), ..command_options(CompletionMode::Hybrid)
        }).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::EchoRejected);
        assert_eq!(result.echo_status(), EchoStatus::TimedOut);
        assert_eq!(session.state(), SessionState::NeedsResync);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn timing_with_no_received_bytes_never_reports_idle_completion() {
    use router_connect_rs::{CommandSession, CommandOptions, CompletionMode, CompletionReason, EchoPolicy, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = session.execute("show silent", CommandOptions {
            timeout: Duration::from_millis(500), echo_policy: EchoPolicy::Disabled,
            ..command_options(CompletionMode::Timing)
        }).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::DeadlineExceeded);
        assert!(result.raw().is_empty());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn cancelled_command_keeps_session_unusable() {
    use router_connect_rs::{CommandSession, CompletionMode, SessionState, vendors::linux::LinuxPrompt};
    let (server, mut cli) = command_transport().await;
    {
        let mut session = CommandSession::discover(&mut cli, &LinuxPrompt, discovery_options()).await.unwrap();
        let result = tokio::time::timeout(Duration::from_millis(100),
            session.execute("show delayed", command_options(CompletionMode::Hybrid))).await;
        assert!(result.is_err());
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("whoami", command_options(CompletionMode::Hybrid)).await.is_err());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

async fn vendor_transport(vendor: mock_ssh::MockVendor) -> (mock_ssh::MockServer, CliTransport) {
    let server = mock_ssh::MockServer::start_vendor(vendor).await.unwrap();
    let cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    (server, cli)
}

#[tokio::test]
async fn vendor_preparation_changes_mock_state_on_same_session_in_order() {
    use router_connect_rs::{VendorSession, VendorDriver, PreparationOptions, PreparationState,
        CompletionMode, vendors::{eos::EosDriver, ios::IosDriver, junos::JunosDriver, frr::FrrDriver}};
    use mock_ssh::MockVendor::*;
    let cases: &[(mock_ssh::MockVendor, &dyn VendorDriver, &[&str], &str)] = &[
        (Eos, &EosDriver, &["terminal length 0"], "PAGING=OFF\nWIDTH=PTY\n"),
        (Ios, &IosDriver, &["terminal length 0", "terminal width 200"], "PAGING=OFF\nWIDTH=200\n"),
        (Junos, &JunosDriver, &["set cli screen-length 0", "set cli screen-width 200"], "PAGING=OFF\nWIDTH=200\n"),
        (Frr, &FrrDriver, &["no terminal paginate"], "PAGING=OFF\nWIDTH=PTY\n"),
    ];
    for (vendor, driver, expected, state) in cases {
        let (server, mut cli) = vendor_transport(*vendor).await;
        {
            let mut session = VendorSession::discover(&mut cli, *driver, discovery_options()).await.unwrap();
            let opts = command_options(CompletionMode::Hybrid);
            let report = session.prepare(PreparationOptions::default(), opts).await.unwrap();
            assert!(report.accepted());
            assert_eq!(report.records.iter().map(|r| r.step.command.as_str()).collect::<Vec<_>>().as_slice(), *expected);
            assert_eq!(session.preparation_state(), PreparationState::Prepared);
            assert!(session.prepare(PreparationOptions::default(), opts).await.is_err());
            let result = session.execute("show vendor status", opts).await.unwrap();
            assert_eq!(result.output(), *state);
            let commands = server.commands();
            let observed: Vec<&str> = commands.iter().map(String::as_str).filter(|c| !c.is_empty()).collect();
            let mut order = expected.to_vec();
            order.push("show vendor status");
            assert_eq!(observed, order);
        }
        cli.disconnect(Duration::from_secs(5)).await.unwrap();
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn preparation_device_rejection_blocks_application_command() {
    use router_connect_rs::{VendorSession, PreparationOptions, PreparationOutcome, PreparationState,
        CompletionMode, SessionState, vendors::eos::EosDriver};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::EosRejected).await;
    {
        let mut session = VendorSession::discover(&mut cli, &EosDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let report = session.prepare(PreparationOptions::default(), opts).await.unwrap();
        assert_eq!(report.outcome, PreparationOutcome::DeviceRejected);
        assert!(report.records[0].result.completed());
        assert_eq!(session.preparation_state(), PreparationState::Failed);
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("show vendor status", opts).await.is_err());
        assert!(!server.commands().iter().any(|c| c == "show vendor status"));
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn preparation_mode_and_width_validation_act_before_any_setup_command() {
    use router_connect_rs::{VendorSession, VendorDriver, PreparationOptions, PreparationState,
        CompletionMode, vendors::{eos::EosDriver, ios::IosDriver}};
    use mock_ssh::MockVendor::*;
    let cases: &[(mock_ssh::MockVendor, &dyn VendorDriver, PreparationOptions)] = &[
        (EosConfig, &EosDriver, PreparationOptions::default()),
        (Ios, &IosDriver, PreparationOptions { terminal_width: Some(600), ..Default::default() }),
    ];
    for (vendor, driver, settings) in cases {
        let (server, mut cli) = vendor_transport(*vendor).await;
        {
            let mut session = VendorSession::discover(&mut cli, *driver, discovery_options()).await.unwrap();
            let opts = command_options(CompletionMode::Hybrid);
            assert!(session.prepare(*settings, opts).await.is_err());
            assert_eq!(session.preparation_state(), PreparationState::Failed);
            assert!(session.execute("show vendor status", opts).await.is_err());
            assert!(server.commands().iter().all(|c| c.is_empty()));
        }
        cli.disconnect(Duration::from_secs(5)).await.unwrap();
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn preparation_timeout_is_a_structured_failure() {
    use router_connect_rs::{VendorSession, PreparationOptions, PreparationOutcome, CommandOptions,
        CompletionMode, CompletionReason, SessionState, vendors::eos::EosDriver};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::EosTimeout).await;
    {
        let mut session = VendorSession::discover(&mut cli, &EosDriver, discovery_options()).await.unwrap();
        let opts = CommandOptions { timeout: Duration::from_millis(650), ..command_options(CompletionMode::Hybrid) };
        let report = session.prepare(PreparationOptions::default(), opts).await.unwrap();
        assert_eq!(report.outcome, PreparationOutcome::CommandFailed);
        assert_eq!(report.records[0].result.reason(), CompletionReason::DeadlineExceeded);
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("show vendor status", opts).await.is_err());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn shell_drivers_do_not_send_environment_modification_commands() {
    use router_connect_rs::{VendorSession, VendorDriver, PreparationOptions, CompletionMode,
        vendors::{linux::LinuxDriver, sonic::SonicDriver}};
    use mock_ssh::MockVendor::*;
    for (vendor, driver) in [(Linux, &LinuxDriver as &dyn VendorDriver), (Sonic, &SonicDriver)] {
        let (server, mut cli) = vendor_transport(vendor).await;
        {
            let mut session = VendorSession::discover(&mut cli, driver, discovery_options()).await.unwrap();
            let opts = command_options(CompletionMode::Hybrid);
            let report = session.prepare(PreparationOptions::default(), opts).await.unwrap();
            assert!(report.accepted());
            assert!(report.records.is_empty());
            assert!(server.commands().iter().all(|c| c.is_empty()));
            assert_eq!(session.execute("whoami", opts).await.unwrap().output(), "tester\n");
        }
        cli.disconnect(Duration::from_secs(5)).await.unwrap();
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn zebra_rs_cli_rejection_does_not_invalidate_a_framed_session() {
    use router_connect_rs::{VendorSession, CompletionMode, CompletionReason, SessionState,
        vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::ZebraRs).await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let invalid = session.execute("show invalid-command", opts).await.unwrap();
        assert_eq!(invalid.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(session.command_error(&invalid).as_deref(), Some("% No such command: show invalid-command"));
        assert_eq!(session.state(), SessionState::Ready);
        let routes = session.execute("show ip route", opts).await.unwrap();
        assert_eq!(routes.reason(), CompletionReason::PromptAndIdle);
        assert!(routes.output().contains("K  *> 0.0.0.0/0"));
        assert!(session.command_error(&routes).is_none());
        assert_eq!(session.state(), SessionState::Ready);
        let commands = server.commands();
        let nonempty: Vec<_> = commands.iter().filter(|c| !c.is_empty()).map(String::as_str).collect();
        assert_eq!(nonempty, vec!["show invalid-command", "show ip route"]);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

async fn zebra_pager_transport() -> (mock_ssh::MockServer, CliTransport) {
    let server = mock_ssh::MockServer::start_vendor(mock_ssh::MockVendor::ZebraRs).await.unwrap();
    let mut settings = config(&server);
    settings.rows = 5;
    settings.columns = 80;
    let cli = CliTransport::connect_with_auth(settings, AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    (server, cli)
}

#[tokio::test]
async fn pager_continuation_and_quit_preserve_payload_and_allow_reuse() {
    use router_connect_rs::{VendorSession, CompletionMode, CompletionReason, SessionState,
        PagerOptions, PagerStats, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = zebra_pager_transport().await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let result = session.execute_paged("show ip route", opts, PagerOptions::default()).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(result.pager_stats(), PagerStats { advances: 2, quits: 1 });
        assert_eq!(result.output(), "Codes: K - kernel\nPAGE ONE\nPAGE TWO\nPAGE THREE\n");
        assert_eq!(server.pager_inputs().as_slice(), b"  q");
        assert_eq!(session.state(), SessionState::Ready);
        let next = session.execute("show invalid-command", opts).await.unwrap();
        assert!(session.command_error(&next).is_some());
        assert_eq!(session.state(), SessionState::Ready);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn pager_limit_keeps_partial_payload_and_needs_resync() {
    use router_connect_rs::{VendorSession, CompletionMode, CompletionReason, SessionState,
        PagerOptions, PagerStats, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = zebra_pager_transport().await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let result = session.execute_paged("show ip route", opts,
            PagerOptions { max_advances: 1, ..Default::default() }).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PagerLimitExceeded);
        assert_eq!(result.pager_stats(), PagerStats { advances: 1, quits: 0 });
        assert!(result.output().contains("PAGE TWO"));
        assert!(!result.output().contains("PAGE THREE"));
        assert_eq!(server.pager_inputs().as_slice(), b" ");
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("show ip route", opts).await.is_err());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn pager_does_not_extend_absolute_deadline() {
    use router_connect_rs::{VendorSession, CommandOptions, CompletionMode, CompletionReason, SessionState,
        PagerOptions, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = zebra_pager_transport().await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = CommandOptions { timeout: Duration::from_millis(650),
            ..command_options(CompletionMode::Hybrid) };
        let result = session.execute_paged("show ip route", opts, PagerOptions::default()).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::DeadlineExceeded);
        assert!(result.elapsed() < Duration::from_secs(2));
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(result.pager_stats().advances <= 1);
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn opted_in_pager_does_not_reply_to_ordinary_colon_output() {
    use router_connect_rs::{VendorSession, CompletionMode, CompletionReason, PagerOptions,
        PagerStats, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = zebra_pager_transport().await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let result = session.execute_paged("show literal-colon", command_options(CompletionMode::Hybrid),
            PagerOptions::default()).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(result.pager_stats(), PagerStats::default());
        assert_eq!(result.output(), "ORDINARY OUTPUT\n:\nAFTER COLON\n");
        assert!(server.pager_inputs().is_empty());
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn pager_does_not_send_quit_if_end_marker_is_transient() {
    use router_connect_rs::{VendorSession, CompletionMode, CompletionReason, PagerOptions,
        PagerStats, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = zebra_pager_transport().await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let result = session.execute_paged("show auto-end", command_options(CompletionMode::Hybrid),
            PagerOptions::default()).await.unwrap();
        assert_eq!(result.reason(), CompletionReason::PromptAndIdle);
        assert_eq!(result.pager_stats(), PagerStats::default());
        assert_eq!(result.output(), "DATA\n");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn zebra_mode_cycle_renegotiates_both_prompts_on_one_connection() {
    use router_connect_rs::{VendorSession, CompletionMode, CliMode, PromptKind, SessionState,
        TransitionOutcome, vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::ZebraRs).await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let enter = session.transition_mode(CliMode::Configuration, opts).await.unwrap();
        assert_eq!(enter.outcome, TransitionOutcome::Confirmed);
        assert_eq!(enter.command.session_state(), SessionState::NeedsResync);
        assert_eq!(enter.confirmation.as_ref().unwrap().current_line().trim_end(), "zebra-lab#");
        assert_eq!(session.prompt().kind(), PromptKind::NetworkConfiguration);
        assert_eq!(session.state(), SessionState::Ready);
        assert!(session.transition_mode(CliMode::Configuration, opts).await.is_err());
        let show = session.execute("show", opts).await.unwrap();
        assert!(show.completed());
        assert_eq!(show.output(), "");
        let exit = session.transition_mode(CliMode::Operational, opts).await.unwrap();
        assert!(exit.confirmed());
        assert_eq!(session.prompt().text(), "zebra-lab>");
        assert_eq!(session.prompt().kind(), PromptKind::NetworkUser);
        assert_eq!(session.state(), SessionState::Ready);
        assert!(session.execute("show ip route", opts).await.unwrap().completed());
        assert_eq!(server.commands().join("|"), "|configure||show|exit||show ip route");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn failed_mode_transitions_do_not_publish_a_new_prompt_or_allow_reuse() {
    use router_connect_rs::{VendorSession, CommandOptions, CompletionMode, CompletionReason, CliMode,
        TransitionOutcome, SessionState, vendors::zebra_rs::ZebraRsDriver};
    use mock_ssh::MockVendor::*;
    for (vendor, outcome, expected_probe) in [
        (ZebraRsModeRejected, TransitionOutcome::CommandFailed, false),
        (ZebraRsModeWrongHost, TransitionOutcome::CommandFailed, false),
        (ZebraRsModeUnstable, TransitionOutcome::ConfirmationFailed, true),
    ] {
        let (server, mut cli) = vendor_transport(vendor).await;
        {
            let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
            let opts = CommandOptions { timeout: Duration::from_secs(2), ..command_options(CompletionMode::Hybrid) };
            let report = session.transition_mode(CliMode::Configuration, opts).await.unwrap();
            assert_eq!(report.outcome, outcome);
            assert_eq!(report.confirmation.is_some(), expected_probe);
            if vendor == ZebraRsModeRejected { assert_eq!(report.command.reason(), CompletionReason::TransitionRejected); }
            if vendor == ZebraRsModeWrongHost { assert_eq!(report.command.reason(), CompletionReason::DeadlineExceeded); }
            assert_eq!(session.state(), SessionState::NeedsResync);
            assert_eq!(session.prompt().text(), "zebra-lab>");
            assert!(session.execute("show ip route", opts).await.is_err());
            assert!(session.transition_mode(CliMode::Configuration, opts).await.is_err());
            let commands = server.commands();
            assert_eq!(commands.join("|"), if expected_probe { "|configure|" } else { "|configure" });
        }
        cli.disconnect(Duration::from_secs(5)).await.unwrap();
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn ordinary_execute_does_not_adopt_changed_prompt() {
    use router_connect_rs::{VendorSession, CommandOptions, CompletionMode, CompletionReason, SessionState,
        vendors::zebra_rs::ZebraRsDriver};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::ZebraRs).await;
    {
        let mut session = VendorSession::discover(&mut cli, &ZebraRsDriver, discovery_options()).await.unwrap();
        let opts = CommandOptions { timeout: Duration::from_secs(1), ..command_options(CompletionMode::Hybrid) };
        let report = session.execute("configure", opts).await.unwrap();
        assert_eq!(report.reason(), CompletionReason::DeadlineExceeded);
        assert_eq!(session.prompt().text(), "zebra-lab>");
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert_eq!(server.commands().join("|"), "|configure");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn nested_context_stack_restores_vendor_prompt_and_preparation_lifo() {
    use router_connect_rs::{VendorSession, CompletionMode, JumpPlan, PreparationOptions,
        PreparationState, SessionState, CliMode, vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver, eos::EosDriver}};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::Jump).await;
    {
        let mut session = VendorSession::discover(&mut cli, &LinuxDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        assert!(session.prepare(PreparationOptions::default(), opts).await.unwrap().accepted());
        assert_eq!(session.context_depth(), 1);
        assert!(session.leave_context(opts).await.is_err());
        assert!(session.enter_context(JumpPlan::new("jump ambiguous", &LinuxDriver, mock_ssh::PROMPT, "exit").unwrap(), opts).await.is_err());
        assert_eq!(server.commands().join("|"), "");
        assert!(session.enter_context(JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "exit").unwrap(), opts).await.unwrap().confirmed());
        assert_eq!(session.context_depth(), 2);
        assert_eq!(session.preparation_state(), PreparationState::NotRequested);
        assert_eq!(session.vendor(), "zebra-rs");
        assert!(session.prepare(PreparationOptions { disable_paging: false, terminal_width: None }, opts).await.unwrap().accepted());
        assert!(session.transition_mode(CliMode::Configuration, opts).await.unwrap().confirmed());
        assert!(session.leave_context(opts).await.is_err());
        assert!(session.transition_mode(CliMode::Operational, opts).await.unwrap().confirmed());
        assert!(session.enter_context(JumpPlan::new("jump ambiguous", &LinuxDriver, mock_ssh::PROMPT, "exit").unwrap(), opts).await.is_err());
        assert!(session.enter_context(JumpPlan::new("jump leaf", &EosDriver, "leaf01#", "exit").unwrap(), opts).await.unwrap().confirmed());
        assert_eq!(session.context_depth(), 3);
        assert_eq!(session.vendor(), "eos");
        assert_eq!(session.preparation_state(), PreparationState::NotRequested);
        assert!(session.execute("show version", opts).await.unwrap().completed());
        assert!(session.leave_context(opts).await.unwrap().confirmed());
        assert_eq!(session.context_depth(), 2);
        assert_eq!(session.vendor(), "zebra-rs");
        assert_eq!(session.prompt().text(), "zebra-lab>");
        assert_eq!(session.preparation_state(), PreparationState::Prepared);
        assert!(session.execute("show ip route", opts).await.unwrap().output().contains("0.0.0.0/0"));
        assert!(session.leave_context(opts).await.unwrap().confirmed());
        assert_eq!(session.context_depth(), 1);
        assert_eq!(session.vendor(), "linux");
        assert_eq!(session.prompt().text(), mock_ssh::PROMPT);
        assert_eq!(session.preparation_state(), PreparationState::Prepared);
        assert_eq!(session.state(), SessionState::Ready);
        assert_eq!(session.execute("whoami", opts).await.unwrap().output(), "tester\n");
        assert_eq!(server.commands().join("|"), "|jump zebra||configure||exit||jump leaf||show version|exit||show ip route|exit||whoami");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn unconfirmed_return_keeps_last_confirmed_stack_and_blocks_further_writes() {
    use router_connect_rs::{VendorSession, CompletionMode, CommandOptions, JumpPlan, SessionState,
        vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::Jump).await;
    {
        let mut session = VendorSession::discover(&mut cli, &LinuxDriver, discovery_options()).await.unwrap();
        let opts = CommandOptions { timeout: Duration::from_secs(2), ..command_options(CompletionMode::Hybrid) };
        assert!(session.enter_context(JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "wrong return").unwrap(), opts).await.unwrap().confirmed());
        assert!(!session.leave_context(opts).await.unwrap().confirmed());
        assert_eq!(session.context_depth(), 2);
        assert_eq!(session.vendor(), "zebra-rs");
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.leave_context(opts).await.is_err());
        assert!(session.execute("show ip route", opts).await.is_err());
        assert_eq!(server.commands().join("|"), "|jump zebra||wrong return");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn cancelled_jump_keeps_session_unusable_and_does_not_push_context() {
    use router_connect_rs::{VendorSession, CompletionMode, JumpPlan, SessionState,
        vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
    let (server, mut cli) = vendor_transport(mock_ssh::MockVendor::Jump).await;
    {
        let mut session = VendorSession::discover(&mut cli, &LinuxDriver, discovery_options()).await.unwrap();
        let opts = command_options(CompletionMode::Hybrid);
        let plan = JumpPlan::new("jump password", &ZebraRsDriver, "zebra-lab>", "exit").unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(500), session.enter_context(plan, opts)).await.is_err());
        assert_eq!(session.context_depth(), 1);
        assert_eq!(session.state(), SessionState::NeedsResync);
        assert!(session.execute("whoami", opts).await.is_err());
        assert!(session.leave_context(opts).await.is_err());
        assert_eq!(server.commands().join("|"), "|jump password");
    }
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[test]
fn jump_plan_rejects_invalid_prompt_and_non_single_line_commands() {
    use router_connect_rs::{JumpPlan, vendors::zebra_rs::ZebraRsDriver};
    assert!(JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "exit").is_ok());
    assert!(JumpPlan::new("jump zebra", &ZebraRsDriver, "tester@mock:~$", "exit").is_err());
    assert!(JumpPlan::new("jump zebra\nexit", &ZebraRsDriver, "zebra-lab>", "exit").is_err());
    assert!(JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "").is_err());
}
