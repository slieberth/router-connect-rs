//! Shared real-SSH fixture contracts used by Rust integration and BDD tests.
use crate::mock_ssh::{MockServer, MockVendor};
use anyhow::{Result, ensure, Context};
use router_connect_rs::{
    AuthMethod, BatchCancellation, CompletionReason, ConnectConfig, JumpPlan,
    PagerOptions, SessionJob, SessionManager, SessionOutcome, SessionPhase, SessionPlan,
    SessionState, VendorDriver, vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver},
};
use std::time::Duration;
use tokio::time::{sleep, timeout};

fn job(id: &str, server: &MockServer, driver: &'static dyn VendorDriver,
    commands: &[&str]) -> SessionJob<'static> {
    let connect = ConnectConfig {
        host: "127.0.0.1".into(), port: server.port(), username: "tester".into(),
        host_fingerprints: vec![server.fingerprint().into()],
        connect_timeout: Duration::from_secs(5), terminal: "vt100".into(), columns: 200, rows: 80,
    };
    let auth = AuthMethod::PrivateKey { path: server.key_path().to_path_buf(), passphrase: None };
    let mut plan = SessionPlan::new(driver, commands.iter().map(|s| (*s).into()).collect());
    plan.discovery.quiet_period = Duration::from_millis(150);
    plan.command_options.prompt_quiet = Duration::from_millis(200);
    plan.command_options.timeout = Duration::from_secs(5);
    SessionJob::new(id, connect, auth, plan)
}

pub async fn ordered_results() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let jobs = vec![job("linux-slow", &a, &LinuxDriver, &["show delayed", "whoami"]),
        job("zebra-fast", &b, &ZebraRsDriver, &["show ip route"])];
    let reports = SessionManager::new(2)?.run(jobs, &BatchCancellation::new()).await?;
    ensure!(reports.len() == 2 && reports.iter().all(|r| r.succeeded()), "expected two successful reports");
    ensure!(reports[0].id == "linux-slow" && reports[1].id == "zebra-fast", "input order lost");
    ensure!(reports[0].commands.len() == 2 && reports[0].commands[0].result.output() == "START\nEND\n"
        && reports[0].commands[1].result.output() == "tester\n", "Linux results not isolated");
    ensure!(reports[1].commands.len() == 1
        && reports[1].commands[0].result.output().contains("0.0.0.0/0")
        && reports[1].vendor == Some("zebra-rs"), "Zebra-RS result not isolated");
    ensure!(a.commands().join("|") == "|show delayed|whoami"
        && b.commands().join("|") == "|show ip route", "PTY command order changed");
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn bounded_cancellation() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start().await?;
    let c = MockServer::start().await?;
    let jobs = vec![job("first", &a, &LinuxDriver, &["show neverprompt", "whoami"]),
        job("second", &b, &LinuxDriver, &["show neverprompt", "whoami"]),
        job("queued", &c, &LinuxDriver, &["whoami"])];
    let cancel = BatchCancellation::new();
    let manager = SessionManager::new(2)?;
    // Both commands must be observed before cancellation. Neither has a
    // final prompt, so overlap is proven by actual SSH writes, not timing.
    let observer = async {
        let observed = timeout(Duration::from_secs(4), async {
            loop {
                if a.commands().iter().any(|s| s == "show neverprompt")
                    && b.commands().iter().any(|s| s == "show neverprompt") { break; }
                sleep(Duration::from_millis(10)).await;
            }
        }).await;
        let queued_untouched = !c.accepted_connection() && c.commands().is_empty();
        cancel.cancel();
        observed.context("two active SSH sessions were not observed")?;
        ensure!(queued_untouched, "third job used a PTY while both slots were occupied");
        Ok::<(), anyhow::Error>(())
    };
    let (reports, observed) = tokio::join!(manager.run(jobs, &cancel), observer);
    observed?;
    let reports = reports?;
    ensure!(reports.len() == 3 && reports.iter().all(|r| r.outcome == SessionOutcome::Cancelled),
        "cancelled batch did not return all three reports");
    ensure!(reports[0].last_state == Some(SessionState::NeedsResync)
        && reports[1].last_state == Some(SessionState::NeedsResync)
        && reports[2].phase == SessionPhase::Queued && reports[2].last_state.is_none(),
        "cancelled work or queued work incorrectly framed");
    ensure!(a.commands().join("|") == "|show neverprompt"
        && b.commands().join("|") == "|show neverprompt" && !c.accepted_connection() && c.commands().is_empty(),
        "a cancelled job sent a further command");
    a.stop().await?; b.stop().await?; c.stop().await?;
    Ok(())
}

pub async fn failure_isolation() -> Result<()> {
    let bad = MockServer::start().await?;
    let silent = MockServer::start().await?;
    let rejected = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let good = MockServer::start().await?;
    let mut bad_job = job("bad-key", &bad, &LinuxDriver, &["whoami"]);
    bad_job.connect.host_fingerprints = vec!["SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into()];
    let mut silent_job = job("command-timeout", &silent, &LinuxDriver, &["show neverprompt", "whoami"]);
    silent_job.plan.command_options.timeout = Duration::from_millis(900);
    let jobs = vec![bad_job, silent_job,
        job("rejected", &rejected, &ZebraRsDriver, &["show invalid-command", "show ip route"]),
        job("healthy", &good, &LinuxDriver, &["whoami"])];
    let reports = SessionManager::new(3)?.run(jobs, &BatchCancellation::new()).await?;
    ensure!(reports.len() == 4, "missing reports");
    ensure!(reports[0].outcome == SessionOutcome::Failed(SessionPhase::Connect)
        && bad.commands().is_empty(), "host-key failure was not isolated");
    ensure!(reports[1].outcome == SessionOutcome::Failed(SessionPhase::Command)
        && reports[1].commands.len() == 1
        && reports[1].commands[0].result.reason() == CompletionReason::DeadlineExceeded
        && reports[1].commands[0].result.output().contains("PARTIAL")
        && silent.commands().join("|") == "|show neverprompt", "command failure did not preserve partial result");
    ensure!(reports[2].outcome == SessionOutcome::DeviceRejected
        && reports[2].commands.len() == 1 && reports[2].commands[0].device_error.is_some()
        && rejected.commands().join("|") == "|show invalid-command", "vendor rejection was not isolated");
    ensure!(reports[3].succeeded() && reports[3].commands[0].result.output() == "tester\n",
        "healthy session did not finish");
    bad.stop().await?; silent.stop().await?; rejected.stop().await?; good.stop().await?;
    Ok(())
}

pub async fn session_deadline() -> Result<()> {
    let a = MockServer::start().await?;
    let mut task = job("budget", &a, &LinuxDriver, &["whoami", "show neverprompt", "whoami"]);
    task.session_timeout = Duration::from_secs(3);
    task.plan.command_options.timeout = Duration::from_secs(15);
    let reports = SessionManager::new(1)?.run(vec![task], &BatchCancellation::new()).await?;
    let r = &reports[0];
    ensure!(r.outcome == SessionOutcome::DeadlineExceeded && r.phase == SessionPhase::Command
        && r.last_state == Some(SessionState::NeedsResync), "session deadline did not interrupt work");
    ensure!(r.commands.len() == 1 && r.commands[0].result.output() == "tester\n",
        "completed command result was lost on session timeout");
    ensure!(a.commands().join("|") == "|whoami|show neverprompt", "deadline allowed another command");
    a.stop().await?;
    Ok(())
}

pub async fn queued_budget() -> Result<()> {
    let a = MockServer::start().await?;
    let b = MockServer::start().await?;
    let first = job("slow", &a, &LinuxDriver, &["show delayed", "show delayed"]);
    let mut second = job("queued", &b, &LinuxDriver, &["whoami"]);
    second.session_timeout = Duration::from_secs(2);
    let reports = SessionManager::new(1)?.run(vec![first, second], &BatchCancellation::new()).await?;
    ensure!(reports.len() == 2 && reports.iter().all(|r| r.succeeded()), "queued session budget expired before admission");
    ensure!(reports[0].elapsed > Duration::from_secs(2)
        && b.commands().join("|") == "|whoami", "fixture did not exercise a queued budget");
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn jump_and_pager() -> Result<()> {
    let a = MockServer::start_vendor(MockVendor::Jump).await?;
    let b = MockServer::start_vendor(MockVendor::ZebraRs).await?;
    let mut jump = job("jump", &a, &LinuxDriver, &["show ip route"]);
    jump.plan.jump = Some(JumpPlan::new("jump zebra", &ZebraRsDriver, "zebra-lab>", "exit")?);
    let mut paged = job("pager", &b, &ZebraRsDriver, &["show ip route"]);
    paged.connect.rows = 5;
    paged.plan.pager = Some(PagerOptions { quiet_period: Duration::from_millis(200), ..PagerOptions::default() });
    let reports = SessionManager::new(2)?.run(vec![jump, paged], &BatchCancellation::new()).await?;
    ensure!(reports.len() == 2 && reports.iter().all(|r| r.succeeded()), "jump/pager batch failed");
    let r = &reports[0];
    ensure!(r.enter.as_ref().is_some_and(|r| r.confirmed()) && r.leave.as_ref().is_some_and(|r| r.confirmed())
        && r.vendor == Some("linux") && r.context_depth == Some(1)
        && r.prompt.as_ref().is_some_and(|p| p.text() == crate::mock_ssh::PROMPT),
        "parent context was not restored");
    ensure!(r.commands[0].result.output().contains("0.0.0.0/0")
        && a.commands().join("|") == "|jump zebra||show ip route|exit|", "jump command result/order incorrect");
    let paged = &reports[1].commands[0].result;
    ensure!(paged.pager_stats().advances == 2 && paged.pager_stats().quits == 1
        && paged.output().contains("PAGE THREE") && b.pager_inputs().as_slice() == b"  q",
        "pager bytes or payload changed");
    a.stop().await?; b.stop().await?;
    Ok(())
}

pub async fn validation_and_precancel() -> Result<()> {
    let a = MockServer::start().await?;
    let manager = SessionManager::new(1)?;
    ensure!(SessionManager::new(0).is_err(), "zero concurrency accepted");
    let duplicate = vec![job("same", &a, &LinuxDriver, &["whoami"]),
        job("same", &a, &LinuxDriver, &["whoami"])];
    ensure!(manager.run(duplicate, &BatchCancellation::new()).await.is_err(), "duplicate IDs accepted");
    let invalid = job("invalid", &a, &LinuxDriver, &["whoami", "true\nwhoami"]);
    let reports = manager.run(vec![invalid], &BatchCancellation::new()).await?;
    ensure!(reports[0].outcome == SessionOutcome::Failed(SessionPhase::Validation), "invalid command was not rejected before I/O");
    let cancel = BatchCancellation::new();
    cancel.cancel();
    let reports = manager.run(vec![job("cancelled", &a, &LinuxDriver, &["whoami"])], &cancel).await?;
    ensure!(reports[0].outcome == SessionOutcome::Cancelled && reports[0].phase == SessionPhase::Queued
        && !a.accepted_connection() && a.commands().is_empty(), "pre-cancelled or invalid batch connected");
    a.stop().await?;
    Ok(())
}

pub async fn run_case(name: &str) -> Result<()> {
    match name {
        "ordered results" => ordered_results().await,
        "bounded cancellation" => bounded_cancellation().await,
        "failure isolation" => failure_isolation().await,
        "session deadline" => session_deadline().await,
        "queued budget" => queued_budget().await,
        "jump and pager" => jump_and_pager().await,
        "validation and pre-cancel" => validation_and_precancel().await,
        _ => anyhow::bail!("unknown concurrency fixture"),
    }
}
