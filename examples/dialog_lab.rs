//! Safe local Bash dialog demonstration; no real password or config change.
use anyhow::{Context, Result, ensure};
use router_connect_rs::{AuthMethod, CommandOptions, ConnectConfig, DialogPlan, DialogStep,
    DiscoveryOptions, RegistryOptions, SessionRegistry, vendors::linux::LinuxDriver};
use std::{env, path::PathBuf, time::Duration};

async fn run(registry: &mut SessionRegistry) -> Result<()> {
    let path = PathBuf::from(env::var_os("RC_LAB_KEY").context("set RC_LAB_KEY")?);
    let fingerprint = env::var("RC_LAB_LINUX_FP").context("set verified RC_LAB_LINUX_FP")?;
    registry.open("linux", ConnectConfig {
        host: "127.0.0.1".into(), port: 22, username: "tester".into(),
        host_fingerprints: vec![fingerprint], connect_timeout: Duration::from_secs(10),
        terminal: "vt100".into(), columns: 200, rows: 80,
    }, AuthMethod::PrivateKey { path, passphrase: None }, &LinuxDriver, DiscoveryOptions::default()).await?;

    let options = CommandOptions::default();
    let command = r#"bash -c 'read -r -p "Confirm? " a; read -rs -p "Demo secret: " b; printf "\nDIALOG FINISHED\n"'"#;
    let plan = DialogPlan::new(vec![
        DialogStep::reply("Confirm? ", "yes")?,
        DialogStep::secret("Demo secret: ", "demo-token")?,
    ], Duration::from_millis(300))?;
    let result = registry.execute_dialog("linux", command, options, &plan).await?;
    println!("Completion: {:?}", result.reason);
    println!("Echo: {:?}", result.echo_status);
    println!("Responses: {}/{}", result.responses_sent, result.expected_steps);
    println!("Session: {:?}", result.session_state);
    println!("Transcript suppressed: {}", result.output.is_none());
    ensure!(result.completed(), "dialog framing failed");
    let followup = registry.execute("linux", "whoami", options, None).await?;
    ensure!(followup.result.completed() && followup.result.output() == "tester\n", "follow-up failed");
    println!("Follow-up whoami: {}", followup.result.output().trim_end());
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    let result = run(&mut registry).await;
    for (_, closed) in registry.shutdown().await { closed?; }
    result
}
