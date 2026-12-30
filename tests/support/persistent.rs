use crate::mock_ssh::{MockServer, MockVendor};
use anyhow::{Result, ensure};
use router_connect_rs::{AuthMethod, CliMode, CommandOptions, ConnectConfig, DiscoveryOptions,
    JumpPlan, PagerOptions, RegistryOptions, SessionRegistry, SessionState,
    VendorDriver, vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
use std::time::Duration;
use tokio::time::{sleep, timeout};

fn config(server: &MockServer) -> ConnectConfig {
    ConnectConfig { host: "127.0.0.1".into(), port: server.port(), username: "tester".into(),
        host_fingerprints: vec![server.fingerprint().into()], connect_timeout: Duration::from_secs(5),
        terminal: "vt100".into(), columns: 200, rows: 80 }
}

fn auth(server: &MockServer) -> AuthMethod {
    AuthMethod::PrivateKey { path: server.key_path().to_path_buf(), passphrase: None }
}

fn discovery() -> DiscoveryOptions {
    DiscoveryOptions { quiet_period: Duration::from_millis(150), ..DiscoveryOptions::default() }
}

fn command() -> CommandOptions {
    CommandOptions { timeout: Duration::from_secs(5), prompt_quiet: Duration::from_millis(200),
        ..CommandOptions::default() }
}

async fn open(registry: &mut SessionRegistry, id: &str, server: &MockServer,
    driver: &'static dyn VendorDriver) -> Result<()> {
    registry.open(id, config(server), auth(server), driver, discovery()).await
}

pub async fn reuse_and_serialization() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start().await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    open(&mut registry, "linux", &a, &LinuxDriver).await?;
    let health = registry.health_check("linux", "whoami", command()).await?;
    ensure!(health.result.output() == "tester\n", "health check failed");
    let (one, two) = tokio::join!(registry.execute("linux", "show version", command(), None),
        registry.execute("linux", "true", command(), None));
    ensure!(one?.result.output() == "Mock OS 1.0\n" && two?.result.output().is_empty(),
        "concurrent requests did not serialize");
    let sent = a.commands();
    ensure!(sent.len() == 4 && sent[0].is_empty() && sent[1] == "whoami"
        && sent[2..].iter().any(|c| c == "show version")
        && sent[2..].iter().any(|c| c == "true"), "duplicate or missing commands/probes");
    // Open a second independent PTY and prove that both can have an
    // outstanding command before either command has a final prompt.
    open(&mut registry, "other", &b, &LinuxDriver).await?;
    let opts = CommandOptions { timeout: Duration::from_secs(8), ..command() };
    let work = async {
        let _ = tokio::join!(registry.execute("linux", "show neverprompt", opts, None),
            registry.execute("other", "show neverprompt", opts, None));
    };
    let observe = async {
        loop {
            if a.commands().iter().any(|c| c == "show neverprompt")
                && b.commands().iter().any(|c| c == "show neverprompt") { break; }
            sleep(Duration::from_millis(10)).await;
        }
    };
    let observed = tokio::select! {
        _ = work => false,
        result = timeout(Duration::from_secs(4), observe) => result.is_ok(),
    };
    ensure!(observed, "independent sessions did not overlap");
    ensure!(registry.snapshot("linux").await?.state == SessionState::NeedsResync
        && registry.snapshot("other").await?.state == SessionState::NeedsResync,
        "cancelled commands were not invalidated");
    ensure!(registry.shutdown().await.len() == 2 && registry.is_empty(), "shutdown did not remove both");
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn idle_capacity() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start().await?;
    let mut registry = SessionRegistry::new(RegistryOptions {
        max_sessions: 1, idle_timeout: Duration::from_millis(150), ..RegistryOptions::default()
    })?;
    open(&mut registry, "a", &a, &LinuxDriver).await?;
    ensure!(open(&mut registry, "a", &b, &LinuxDriver).await.is_err(), "duplicate ID accepted");
    ensure!(open(&mut registry, "b", &b, &LinuxDriver).await.is_err(), "capacity exceeded");
    sleep(Duration::from_millis(250)).await;
    ensure!(registry.snapshot("a").await?.expired, "entry not expired");
    ensure!(registry.execute("a", "whoami", command(), None).await.is_err(),
        "expired session accepted new command");
    ensure!(a.commands().join("|").is_empty() && !b.accepted_connection(), "invalid operation sent bytes");
    let reaped = registry.reap_idle().await;
    ensure!(reaped.len() == 1 && reaped[0].0 == "a" && registry.is_empty(), "idle session not removed");
    ensure!(reaped[0].1.is_ok(), "idle disconnect failed");
    open(&mut registry, "b", &b, &LinuxDriver).await?;
    registry.close("b").await?;
    ensure!(registry.is_empty(), "close retained the entry");
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn invalidation_reconnect() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start().await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    open(&mut registry, "device", &a, &LinuxDriver).await?;
    let opts = CommandOptions { timeout: Duration::from_millis(800), ..command() };
    let failed = registry.execute("device", "show neverprompt", opts, None).await?;
    ensure!(!failed.result.completed() && failed.result.output().contains("PARTIAL"), "no partial timeout result");
    ensure!(registry.snapshot("device").await?.state == SessionState::NeedsResync, "timeout did not invalidate session");
    ensure!(registry.execute("device", "whoami", command(), None).await.is_err(), "unsafe reuse");
    ensure!(a.commands().join("|") == "|show neverprompt", "unsafe command transmitted");
    registry.reconnect("device", config(&b), auth(&b), &LinuxDriver, discovery()).await?;
    ensure!(registry.execute("device", "whoami", command(), None).await?.result.output() == "tester\n",
        "explicit replacement did not recover");
    registry.close("device").await?;
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn unsolicited_data() -> Result<()> {
    let a = MockServer::start().await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    open(&mut registry, "device", &a, &LinuxDriver).await?;
    let result = registry.execute("device", "show unsolicited", command(), None).await?;
    ensure!(result.result.output() == "OK\n", "fixture did not complete before asynchronous event");
    sleep(Duration::from_millis(650)).await;
    ensure!(registry.execute("device", "whoami", command(), None).await.is_err(),
        "unsolicited data did not stop a subsequent command");
    ensure!(registry.snapshot("device").await?.state == SessionState::NeedsResync
        && a.commands().join("|") == "|show unsolicited", "reuse did not fail closed");
    registry.close("device").await?;
    a.stop().await?;
    Ok(())
}

pub async fn jump_mode() -> Result<()> {
    let a = MockServer::start_vendor(MockVendor::Jump).await?;
    let b = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    open(&mut registry, "hop", &a, &LinuxDriver).await?;
    open(&mut registry, "zebra", &b, &ZebraRsDriver).await?;
    let plan = JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "exit")?;
    ensure!(registry.enter_context("hop", plan, command()).await?.confirmed(), "jump not confirmed");
    ensure!(registry.snapshot("hop").await?.context_depth == 2, "nested depth lost");
    let first = registry.execute("hop", "show ip route", command(), None).await?;
    let second = registry.execute("hop", "show ip route", command(), None).await?;
    ensure!(first.result.output().contains("0.0.0.0/0") && second.result.output().contains("0.0.0.0/0"),
        "nested command reuse failed");
    ensure!(registry.leave_context("hop", command()).await?.confirmed(), "return not confirmed");
    let root = registry.snapshot("hop").await?;
    ensure!(root.context_depth == 1 && root.vendor == "linux", "parent not restored");
    ensure!(registry.health_check("hop", "whoami", command()).await?.result.output() == "tester\n",
        "root not reusable");
    ensure!(registry.transition_mode("zebra", CliMode::Configuration, command()).await?.confirmed(), "mode entry failed");
    ensure!(registry.transition_mode("zebra", CliMode::Operational, command()).await?.confirmed(), "mode return failed");
    ensure!(registry.snapshot("zebra").await?.prompt.text() == "zebra-lab>", "wrong restored mode");
    ensure!(a.commands().join("|") == "|jump zebra||show ip route|show ip route|exit||whoami",
        "nested context was unexpectedly rediscovered");
    registry.close("hop").await?; registry.close("zebra").await?;
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn pager_and_rejection() -> Result<()> {
    let a = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    let mut cfg = config(&a); cfg.rows = 5;
    registry.open("zebra", cfg, auth(&a), &ZebraRsDriver, discovery()).await?;
    let paged = registry.execute("zebra", "show ip route", command(), Some(PagerOptions::default())).await?;
    ensure!(paged.result.output().contains("PAGE THREE") && a.pager_inputs().as_slice() == b"  q", "pager transcript incomplete");
    let rejected = registry.execute("zebra", "show invalid-command", command(), None).await?;
    ensure!(rejected.device_error.is_some() && registry.snapshot("zebra").await?.state == SessionState::Ready,
        "framed rejection should not corrupt session");
    registry.close("zebra").await?;
    a.stop().await?;
    Ok(())
}

pub async fn run_case(name: &str) -> Result<()> {
    match name {
        "reuse and serialization" => reuse_and_serialization().await,
        "idle capacity" => idle_capacity().await,
        "invalidation reconnect" => invalidation_reconnect().await,
        "unsolicited data" => unsolicited_data().await,
        "jump mode" => jump_mode().await,
        "pager and rejection" => pager_and_rejection().await,
        _ => anyhow::bail!("unknown persistent fixture"),
    }
}
