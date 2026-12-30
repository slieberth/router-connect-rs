use crate::mock_ssh::{MockServer, MockVendor};
use anyhow::{Result, ensure};
use router_connect_rs::{AuthMethod, CliTransport, CommandOptions, CompletionReason, ConnectConfig,
    DiscoveryOptions, JumpPlan, Prompt, ReadEvent, RegistryOptions, SessionRegistry, SessionState,
    TerminalParser, vendors::{linux::{LinuxDriver, LinuxPrompt}, zebra_rs::ZebraRsDriver}};
use std::{process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

fn config(mock: &MockServer) -> ConnectConfig {
    ConnectConfig { host: "127.0.0.1".into(), port: mock.port(), username: "tester".into(),
        host_fingerprints: vec![mock.fingerprint().into()], connect_timeout: Duration::from_secs(5),
        terminal: "vt100".into(), columns: 200, rows: 80 }
}

fn auth(mock: &MockServer) -> AuthMethod {
    AuthMethod::PrivateKey { path: mock.key_path().to_path_buf(), passphrase: None }
}

fn discovery() -> DiscoveryOptions {
    DiscoveryOptions { quiet_period: Duration::from_millis(150), ..DiscoveryOptions::default() }
}

async fn registry(mock: &MockServer) -> Result<SessionRegistry> {
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    registry.open("device", config(mock), auth(mock), &LinuxDriver, discovery()).await?;
    Ok(registry)
}

async fn strict_case(strict: bool) -> Result<()> {
    let mock = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let mut cli = Command::new(env!("CARGO_BIN_EXE_router-connect"));
    cli.args(["--host", "127.0.0.1", "--port", &mock.port().to_string(), "--username", "tester",
        "--fingerprint", mock.fingerprint(), "--execute", "zebra-rs", "--command", "show invalid-command",
        "--timeout", "8", "--key"]).arg(mock.key_path()).stdin(Stdio::null()).kill_on_drop(true);
    if strict { cli.arg("--strict-device-errors"); }
    let output = timeout(Duration::from_secs(15), cli.output()).await??;
    ensure!(output.status.success() != strict, "unexpected strict/default CLI process status");
    ensure!(String::from_utf8_lossy(&output.stdout).contains("Session state: Ready")
        && String::from_utf8_lossy(&output.stderr).contains("Device CLI error:"),
        "framed device rejection was not reported");
    mock.stop().await
}

pub async fn run_case(case: &str) -> Result<()> {
    match case {
        "config" => {
            let mock = MockServer::start().await?;
            ensure!(config(&mock).validate().is_ok(), "valid configuration rejected");
            let mut cfg = config(&mock);
            cfg.host_fingerprints = vec!["SHA256:fixture".into()];
            ensure!(CliTransport::connect_with_auth(cfg, auth(&mock)).await.is_err(), "malformed fingerprint accepted");
            let mut cfg = config(&mock); cfg.port = 0;
            ensure!(cfg.validate().is_err(), "zero port accepted");
            let mut cfg = config(&mock); cfg.host = "host name".into();
            ensure!(cfg.validate().is_err(), "invalid host accepted");
            let mut cfg = config(&mock); cfg.terminal = "vt100\n".into();
            ensure!(cfg.validate().is_err(), "invalid terminal accepted");
            let mut cfg = config(&mock); cfg.columns = 65536;
            ensure!(cfg.validate().is_err(), "oversized PTY accepted");
            let mut cfg = config(&mock); cfg.connect_timeout = Duration::MAX;
            ensure!(cfg.validate().is_err() && !mock.accepted_connection(), "invalid configuration caused I/O");
            mock.stop().await?;
        }
        "deadlines" => {
            let mock = MockServer::start().await?;
            let mut transport = CliTransport::connect_with_auth(config(&mock), auth(&mock)).await?;
            ensure!(transport.read(Duration::MAX).await.is_err(), "overflowing read accepted");
            ensure!(transport.write(b"whoami\n", Duration::MAX).await.is_err(), "overflowing write accepted");
            ensure!(transport.write(b"whoami\n", Duration::ZERO).await.is_err(), "zero write deadline accepted");
            let mut parser = TerminalParser::new();
            loop {
                match transport.read(Duration::from_secs(2)).await? {
                    ReadEvent::Data(data) => parser.push(&data)?,
                    _ => anyhow::bail!("mock startup data missing"),
                }
                if parser.text().ends_with("tester@mock:~$ ") { break; }
            }
            ensure!(mock.commands().is_empty(), "invalid write sent bytes");
            ensure!(CommandOptions { timeout: Duration::MAX, ..CommandOptions::default() }.validate().is_err(),
                "overflowing command budget accepted");
            transport.disconnect(Duration::from_secs(2)).await?;
            mock.stop().await?;
        }
        "startup" => {
            let mock = MockServer::start_vendor(MockVendor::EarlyShellData).await?;
            let mut registry = registry(&mock).await?;
            ensure!(registry.execute("device", "whoami", CommandOptions::default(), None).await?.result.output() == "tester\n",
                "early shell data lost or reordered");
            registry.close("device").await?;
            mock.stop().await?;
        }
        "capture" => {
            let mock = MockServer::start().await?;
            let mut registry = registry(&mock).await?;
            let mut options = CommandOptions::default();
            options.limits.max_raw_bytes = 12;
            let result = registry.execute("device", "show version", options, None).await?;
            ensure!(result.result.reason() == CompletionReason::CaptureError
                && result.result.raw().len() <= 12, "capture limit not enforced");
            ensure!(registry.snapshot("device").await?.state == SessionState::NeedsResync
                && registry.execute("device", "whoami", CommandOptions::default(), None).await.is_err(),
                "capture failure allowed reuse");
            registry.close("device").await?;
            mock.stop().await?;
        }
        "strict" => { strict_case(false).await?; strict_case(true).await?; }
        "canonical" => {
            let prompt = Prompt::candidate("tester@mock:~$  ", &LinuxPrompt).ok_or_else(|| anyhow::anyhow!("prompt rejected"))?;
            ensure!(prompt.text() == "tester@mock:~$", "prompt not canonical");
            let mut parser = TerminalParser::new();
            parser.push(b"tester@mock:~$ ")?;
            ensure!(prompt.matches(&parser), "canonical exact match failed");
            parser.push(b"suffix")?;
            ensure!(!prompt.matches(&parser), "canonicalization permitted a suffix");
            let jump = JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab> ", "exit")?;
            ensure!(jump.expected_prompt().text() == "zebra-lab>", "jump prompt not canonical");
        }
        "reconnect" => {
            let mock = MockServer::start().await?;
            let replacement = MockServer::start().await?;
            let mut registry = registry(&mock).await?;
            let mut cfg = config(&replacement);
            cfg.host_fingerprints.clear();
            ensure!(registry.reconnect("device", cfg, auth(&replacement), &LinuxDriver, discovery()).await.is_err(),
                "invalid replacement accepted");
            ensure!(!replacement.accepted_connection() && registry.snapshot("device").await?.state == SessionState::Ready,
                "invalid reconnect removed original entry");
            ensure!(registry.execute("device", "whoami", CommandOptions::default(), None).await?.result.output() == "tester\n",
                "original entry not reusable");
            registry.close("device").await?;
            mock.stop().await?;
            replacement.stop().await?;
        }
        _ => anyhow::bail!("unknown release contract"),
    }
    Ok(())
}
