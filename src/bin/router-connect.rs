use anyhow::{Result, bail, ensure};
use clap::Parser;
use router_connect_rs::{AuthMethod, CliTransport, ConnectConfig, ReadEvent};
use std::{path::PathBuf, time::Duration};
use tokio::time::Instant;

#[derive(Parser)]
#[command(version, about = "Raw SSH PTY diagnostic (not a prompt-aware command engine)")]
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
    #[arg(long)]
    command: Option<String>,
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
    let deadline = Instant::now() + overall;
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

// Do not execute escape sequences received from a remote host in the local terminal.
fn visible(data: &[u8]) -> String {
    String::from_utf8_lossy(data).chars().map(|ch| match ch {
        '\n' | '\t' => ch.to_string(),
        c if c.is_control() => c.escape_default().to_string(),
        c => c.to_string(),
    }).collect()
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
    ensure!(idle < limit, "idle timeout must be shorter than overall timeout");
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
    let mut cli = CliTransport::connect_with_auth(ConnectConfig {
        host: args.host, port: args.port, username: args.username,
        host_fingerprints: args.fingerprint, connect_timeout: limit,
        terminal: args.terminal, columns: args.columns, rows: args.rows,
    }, auth).await?;
    eprintln!("SSH authenticated; PTY and shell accepted.");

    let run: Result<()> = async {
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
    fn escapes_terminal_control_sequences() {
        assert_eq!(visible(b"abc\x1b[31m\r\n"), "abc\\u{1b}[31m\\r\n");
    }
}
