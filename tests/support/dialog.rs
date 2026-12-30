use crate::mock_ssh::{MockServer, MockVendor};
use anyhow::{Result, ensure};
use router_connect_rs::{AuthMethod, CommandOptions, CompletionMode, CompletionReason, ConnectConfig,
    DialogPlan, DialogStep, DiscoveryOptions, JumpPlan, RegistryOptions, SessionRegistry, SessionState,
    vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
use std::time::Duration;

fn options() -> CommandOptions {
    CommandOptions { timeout: Duration::from_secs(3), prompt_quiet: Duration::from_millis(150),
        ..CommandOptions::default() }
}
fn quiet() -> Duration { Duration::from_millis(150) }
fn password() -> Result<DialogPlan> {
    DialogPlan::new(vec![DialogStep::secret("Password: ", "demo-token")?], quiet())
}
fn sequence() -> Result<DialogPlan> {
    DialogPlan::new(vec![DialogStep::reply("Confirm? ", "yes")?,
        DialogStep::secret("Password: ", "demo-token")?], quiet())
}
async fn fixture() -> Result<(MockServer, SessionRegistry)> {
    let mock = MockServer::start_vendor(MockVendor::Jump).await?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    registry.open("lab", ConnectConfig { host: "127.0.0.1".into(), port: mock.port(),
        username: "tester".into(), host_fingerprints: vec![mock.fingerprint().into()],
        connect_timeout: Duration::from_secs(5), terminal: "vt100".into(), columns: 200, rows: 80 },
        AuthMethod::PrivateKey { path: mock.key_path().to_path_buf(), passphrase: None },
        &LinuxDriver, DiscoveryOptions { quiet_period: quiet(), ..DiscoveryOptions::default() }).await?;
    Ok((mock, registry))
}
async fn cleanup(mock: MockServer, mut registry: SessionRegistry) -> Result<()> {
    registry.close("lab").await?;
    mock.stop().await
}

pub async fn run_case(case: &str) -> Result<()> {
    let (mock, registry) = fixture().await?;
    match case {
        "sequence" => {
            let result = registry.execute_dialog("lab", "dialog sequence", options(), &sequence()?).await?;
            ensure!(result.completed() && result.responses_sent == 2, "sequence did not complete");
            ensure!(result.output.is_none() && !format!("{result:?}").contains("demo-token"), "secret capture exposed");
            ensure!(registry.execute("lab", "whoami", options(), None).await?.result.output() == "tester\n", "session not reusable");
        }
        "public" => {
            let plan = DialogPlan::new(vec![DialogStep::reply("Confirm? ", "yes")?], quiet())?;
            let result = registry.execute_dialog("lab", "dialog public", options(), &plan).await?;
            ensure!(result.completed() && result.output.as_deref().is_some_and(|s| s.contains("OK")), "public dialog failed");
        }
        "repeat" => {
            let result = registry.execute_dialog("lab", "dialog repeat", options(), &password()?).await?;
            ensure!(result.reason == CompletionReason::DialogUnexpected && result.responses_sent == 1
                && result.output.is_none(), "repeated challenge was not rejected");
        }
        "wrong order" => {
            let result = registry.execute_dialog("lab", "dialog wrong order", options(), &sequence()?).await?;
            ensure!(result.reason == CompletionReason::DialogUnexpected && result.responses_sent == 0,
                "out-of-order response accepted");
        }
        "echo gate" => {
            let result = registry.execute_dialog("lab", "dialog noecho", options(), &password()?).await?;
            ensure!(result.reason == CompletionReason::EchoRejected && result.responses_sent == 0, "echo gate failed");
        }
        "missing step" => {
            let result = registry.execute_dialog("lab", "dialog missing", options(), &password()?).await?;
            ensure!(result.reason == CompletionReason::DialogIncomplete && result.responses_sent == 0, "missing step accepted");
        }
        "unknown deadline" => {
            let opts = CommandOptions { timeout: Duration::from_millis(850), ..options() };
            let result = registry.execute_dialog("lab", "dialog unknown", opts, &password()?).await?;
            ensure!(result.reason == CompletionReason::DeadlineExceeded && result.responses_sent == 0,
                "unknown challenge authorized a response");
        }
        "jump" => {
            let jump = JumpPlan::new("jump dialog", &ZebraRsDriver, "zebra-lab>", "exit")?;
            let result = registry.enter_context_dialog("lab", jump, options(), &password()?).await?;
            ensure!(result.confirmed() && result.dialog.output.is_none() && result.dialog.responses_sent == 1,
                "interactive jump not confirmed");
            ensure!(registry.snapshot("lab").await?.context_depth == 2, "context not published");
            ensure!(registry.execute("lab", "show ip route", options(), None).await?.result.output().contains("0.0.0.0/0"),
                "target command failed");
            ensure!(registry.leave_context("lab", options()).await?.confirmed(), "return failed");
            ensure!(registry.snapshot("lab").await?.context_depth == 1, "parent not restored");
        }
        "jump failure" => {
            let jump = JumpPlan::new("dialog repeat", &ZebraRsDriver, "zebra-lab>", "exit")?;
            let result = registry.enter_context_dialog("lab", jump, options(), &password()?).await?;
            ensure!(!result.confirmed() && result.dialog.reason == CompletionReason::DialogUnexpected
                && result.dialog.responses_sent == 1, "failed jump was accepted");
            let snapshot = registry.snapshot("lab").await?;
            ensure!(snapshot.context_depth == 1 && snapshot.vendor == "linux"
                && snapshot.state == SessionState::NeedsResync, "failed jump changed confirmed context");
        }
        "cancel" => {
            let plan = password()?;
            // Wait longer than the registry boundary, but less than the
            // command deadline. The unknown question never receives a reply.
            let result = tokio::time::timeout(Duration::from_millis(650),
                registry.execute_dialog("lab", "dialog unknown", options(), &plan)).await;
            ensure!(result.is_err(), "dialog did not remain pending");
            ensure!(registry.snapshot("lab").await?.state == SessionState::NeedsResync,
                "cancelled dialog left session ready");
            ensure!(registry.execute("lab", "whoami", options(), None).await.is_err(), "cancelled dialog allowed reuse");
        }
        "invalid" => {
            ensure!(DialogStep::secret("Password: ", "token\nextra").is_err(), "multiline reply accepted");
            ensure!(DialogPlan::new(vec![DialogStep::reply("Same?", "yes")?, DialogStep::reply("Same?", "no")?], quiet()).is_err(),
                "duplicate markers accepted");
            let opts = CommandOptions { mode: CompletionMode::Timing, ..options() };
            ensure!(registry.execute_dialog("lab", "dialog repeat", opts, &password()?).await.is_err(), "timing allowed");
            ensure!(registry.snapshot("lab").await?.state == SessionState::Ready && mock.commands().join("|").is_empty(),
                "invalid plan sent command or invalidated ready session");
        }
        _ => anyhow::bail!("unknown dialog test"),
    }
    if matches!(case, "repeat" | "wrong order" | "echo gate" | "missing step" | "unknown deadline") {
        ensure!(registry.snapshot("lab").await?.state == SessionState::NeedsResync, "failed dialog left session ready");
        ensure!(registry.execute("lab", "whoami", options(), None).await.is_err(), "unsafe reuse");
    }
    cleanup(mock, registry).await
}
