//! Explicit opt-in local lab: retain three named authenticated sessions.
use anyhow::{Context, Result, ensure};
use router_connect_rs::{AuthMethod, CommandOptions, ConnectConfig, DiscoveryOptions,
    JumpPlan, RegistryOptions, SessionRegistry, SessionCommandRecord,
    vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
use std::{env, path::{Path, PathBuf}, time::Duration};

fn config(port: u16, fp: &str) -> ConnectConfig {
    ConnectConfig { host: "127.0.0.1".into(), port, username: "tester".into(),
        host_fingerprints: vec![fp.into()], connect_timeout: Duration::from_secs(10),
        terminal: "vt100".into(), columns: 200, rows: 80 }
}

fn auth(key: &Path) -> AuthMethod {
    AuthMethod::PrivateKey { path: key.to_path_buf(), passphrase: None }
}

fn show(id: &str, record: SessionCommandRecord) -> Result<()> {
    println!("{id}: {:?} -> {:?}: {:?}", record.command, record.result.reason(), record.result.output());
    ensure!(record.result.completed() && record.device_error.is_none(), "command failed for {id}");
    Ok(())
}

async fn run(registry: &mut SessionRegistry, key: &Path, linux: &str, zebra: &str) -> Result<()> {
    registry.open("linux", config(22, linux), auth(key), &LinuxDriver, DiscoveryOptions::default()).await?;
    registry.open("direct", config(2222, zebra), auth(key), &ZebraRsDriver, DiscoveryOptions::default()).await?;
    registry.open("jump", config(22, linux), auth(key), &LinuxDriver, DiscoveryOptions::default()).await?;
    let options = CommandOptions::default();
    let plan = JumpPlan::new("ssh -tt -F ~/.ssh/zebra-jump.conf zebra-hop",
        &ZebraRsDriver, "zebra-lab>", "exit")?;
    ensure!(registry.enter_context("jump", plan, options).await?.confirmed(), "jump failed");
    for round in 1..=2 {
        println!("Round {round}: reusing {} named SSH sessions", registry.len());
        let (a, b, c) = tokio::join!(registry.execute("linux", "whoami", options, None),
            registry.execute("direct", "show ip route", options, None),
            registry.execute("jump", "show ip route", options, None));
        show("linux", a?)?; show("direct", b?)?; show("jump", c?)?;
        let state = registry.snapshot("jump").await?;
        println!("jump: depth={}, vendor={}", state.context_depth, state.vendor);
        ensure!(state.context_depth == 2, "nested context lost");
    }
    ensure!(registry.leave_context("jump", options).await?.confirmed(), "return failed");
    show("jump parent", registry.health_check("jump", "whoami", options).await?)?;
    let state = registry.snapshot("jump").await?;
    println!("jump returned: depth={}, vendor={}", state.context_depth, state.vendor);
    ensure!(state.context_depth == 1 && state.vendor == "linux", "parent not restored");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let key = PathBuf::from(env::var_os("RC_LAB_KEY").context("set RC_LAB_KEY")?);
    ensure!(key.is_file(), "RC_LAB_KEY must name an existing private key");
    let linux = env::var("RC_LAB_LINUX_FP").context("set verified RC_LAB_LINUX_FP")?;
    let zebra = env::var("RC_LAB_ZEBRA_FP").context("set verified RC_LAB_ZEBRA_FP")?;
    let mut registry = SessionRegistry::new(RegistryOptions::default())?;
    let result = run(&mut registry, &key, &linux, &zebra).await;
    let closed = registry.shutdown().await;
    for (id, status) in closed {
        println!("Closed {id}: {}", if status.is_ok() { "OK" } else { "disconnect error" });
        status?;
    }
    result
}
