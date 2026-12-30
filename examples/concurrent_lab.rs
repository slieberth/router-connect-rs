//! Explicit opt-in local lab example; no external router discovery or credentials.
use anyhow::{Context, Result, ensure};
use router_connect_rs::{AuthMethod, BatchCancellation, ConnectConfig, JumpPlan,
    SessionJob, SessionManager, SessionPlan, vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};
use std::{env, path::{Path, PathBuf}, time::Duration};

fn config(port: u16, fingerprint: &str) -> ConnectConfig {
    ConnectConfig {
        host: "127.0.0.1".into(), port, username: "tester".into(),
        host_fingerprints: vec![fingerprint.into()], connect_timeout: Duration::from_secs(10),
        terminal: "vt100".into(), columns: 200, rows: 80,
    }
}

fn auth(key: &Path) -> AuthMethod {
    AuthMethod::PrivateKey { path: key.to_path_buf(), passphrase: None }
}

#[tokio::main]
async fn main() -> Result<()> {
    let key = PathBuf::from(env::var_os("RC_LAB_KEY").context("set RC_LAB_KEY")?);
    ensure!(key.is_file(), "RC_LAB_KEY must name an existing private key");
    let linux_fp = env::var("RC_LAB_LINUX_FP").context("set verified RC_LAB_LINUX_FP")?;
    let zebra_fp = env::var("RC_LAB_ZEBRA_FP").context("set verified RC_LAB_ZEBRA_FP")?;
    ensure!([&linux_fp, &zebra_fp].iter().all(|fp| fp.starts_with("SHA256:")),
        "use verified SHA256 host fingerprints");
    let limit = env::args().nth(1).map(|arg| arg.parse::<usize>()).transpose()
        .context("max_concurrent must be a positive integer")?.unwrap_or(2);
    let mut jump = SessionPlan::new(&LinuxDriver, vec!["show ip route".into()]);
    jump.jump = Some(JumpPlan::new("ssh -tt -F ~/.ssh/zebra-jump.conf zebra-hop",
        &ZebraRsDriver, "zebra-lab>", "exit")?);
    let jobs = vec![
        SessionJob::new("linux", config(22, &linux_fp), auth(&key),
            SessionPlan::new(&LinuxDriver, vec!["whoami".into(), "uname -s".into()])),
        SessionJob::new("zebra-direct", config(2222, &zebra_fp), auth(&key),
            SessionPlan::new(&ZebraRsDriver, vec!["show ip route".into()])),
        SessionJob::new("zebra-via-jump", config(22, &linux_fp), auth(&key), jump),
    ];
    let cancellation = BatchCancellation::new();
    let manager = SessionManager::new(limit)?;
    println!("Max concurrent sessions: {}", manager.max_concurrent());
    let reports = manager.run(jobs, &cancellation).await?;
    let all_ok = reports.iter().all(|report| report.succeeded());
    for r in reports {
        println!("{}: {:?}, phase={:?}, elapsed={} ms, context={:?}, vendor={:?}",
            r.id, r.outcome, r.phase, r.elapsed.as_millis(), r.context_depth, r.vendor);
        if let Some(error) = r.error { eprintln!("  error: {error:?}"); }
        if let Some(error) = r.cleanup_error { eprintln!("  cleanup: {error:?}"); }
        for record in r.commands {
            // Escaped diagnostic display, never transmit remote control bytes to a terminal.
            println!("  {:?}: {:?}, {:?}", record.command, record.result.reason(), record.result.output());
            if let Some(error) = record.device_error { eprintln!("  device rejected: {error:?}"); }
        }
    }
    ensure!(all_ok, "one or more session jobs failed");
    Ok(())
}
