mod mock_ssh;
#[path = "support/concurrency.rs"]
mod concurrency;
#[path = "support/persistent.rs"]
mod persistent;
#[path = "support/dialog.rs"]
mod dialog;
#[path = "support/release.rs"]
mod release;

#[path = "fixtures/terminal.rs"]
mod terminal_fixtures;
use router_connect_rs::{TerminalParser, AuthMethod, CliTransport, ConnectConfig,
    DiscoveryOptions, DiscoveryResult, PromptTracker,
    vendors::{PromptProfile, linux::LinuxPrompt, network_cli::NetworkCliPrompt, junos::JunosPrompt}};

#[path = "bdd/allure.rs"]
mod allure;

use cucumber::{World as _, given, then, when, event::ScenarioFinished};
use futures::FutureExt as _;
use serde_json::{Value, json};
use std::{env, ffi::OsString, fmt, path::PathBuf, process::{Output, Stdio}, time::Duration};
use tokio::{process::Command, time::timeout};
use uuid::Uuid;

const BIN: &str = env!("CARGO_BIN_EXE_router-connect");
const BAD_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const LOGIN_OK: &str = "SSH authenticated; PTY and shell accepted.";

#[derive(Default, cucumber::World)]
struct BddWorld {
    output: Option<Output>,
    concurrency_result: Option<Result<(), String>>,
    persistent_result: Option<Result<(), String>>,
    dialog_result: Option<Result<(), String>>,
    release_result: Option<Result<(), String>>,
    terminal_fixture: Option<&'static terminal_fixtures::Fixture>,
    terminal: Option<TerminalParser>,
    prompt_transport: Option<CliTransport>,
    prompt_tracker: PromptTracker,
    prompt_capture: Option<DiscoveryResult>,
    prompt_error: Option<String>,
    mock: Option<mock_ssh::MockServer>,
    command: Option<String>,
    key: Option<PathBuf>,
    fingerprint: Option<String>,
    steps: Vec<Value>,
    failure: String,
    start: u64,
}

// Do not allow the framework to dump environment configuration or raw output.
impl fmt::Debug for BddWorld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BddWorld").field("steps", &self.steps.len()).finish()
    }
}

impl BddWorld {
    fn record(&mut self, name: &str, start: u64, ok: bool, message: &str) {
        if self.start == 0 { self.start = start; }
        self.steps.push(json!({
            "name": name, "status": if ok {"passed"} else {"failed"},
            "stage": "finished", "start": start, "stop": allure::now_ms(),
            "statusDetails": {"message": if ok {""} else {message}},
        }));
        if !ok {
            self.failure = message.to_owned();
            panic!("{message}");
        }
    }

    fn check(&mut self, name: &str, ok: bool, message: &str) {
        self.record(name, allure::now_ms(), ok, message);
    }

    fn stdout(&self) -> String {
        self.output.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    fn stderr(&self) -> String {
        self.output.as_ref().map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default()
    }

    fn succeeded(&self) -> bool {
        self.output.as_ref().is_some_and(|o| o.status.success())
    }

    fn failed(&self) -> bool {
        self.output.as_ref().is_some_and(|o| !o.status.success())
    }

    fn ssh_args(&self, key: &std::path::Path, fingerprint: &str) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["--host", "127.0.0.1", "--username", "tester", "--fingerprint", fingerprint, "--key"]
            .into_iter().map(OsString::from).collect();
        args.push(key.as_os_str().to_owned());
        if let Some(mock) = &self.mock {
            args.extend([OsString::from("--port"), OsString::from(mock.port().to_string())]);
        }
        args
    }

    // Test helper only: work on the diagnostic CLI's escaped representation.
    // The diagnostic CLI contract is intentionally separate from the Terminal Parser.
    fn command_lines(&self) -> Vec<String> {
        let stdout = self.stdout();
        let Some((_, body)) = stdout.split_once("--- command stream (") else { return vec![]; };
        let Some((_, body)) = body.split_once('\n') else { return vec![]; };
        body.replace(r"\u{1b}[?2004h", "").replace(r"\u{1b}[?2004l", "")
            .replace(r"\r", "").lines().map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty()).collect()
    }

    fn payload_lines(&self) -> Vec<String> {
        let mut lines = self.command_lines();
        if self.command.as_deref() == lines.first().map(String::as_str) && !lines.is_empty() {
            lines.remove(0);
        }
        if lines.last().is_some_and(|line| line == &self.expected_prompt()) { lines.pop(); }
        lines
    }

    fn expected_prompt(&self) -> String {
        if self.mock.is_some() { mock_ssh::PROMPT.to_owned() } else { expected_prompt() }
    }

    // Attach command output, not login banners/MOTD; no key contents or credentials.
    fn transcript(&self) -> Option<String> {
        let output = self.output.as_ref()?;
        let stdout = self.stdout();
        let safe_stdout = if self.key.is_some() {
            stdout.find("--- command stream (").or_else(|| stdout.find("Completion reason: ")).or_else(|| stdout.find("Echo status: "))
                .map(|i| &stdout[i..]).unwrap_or("")
        } else { stdout.as_str() };
        Some(format!("Command: {}\nExit status: {}\n\nSTDOUT\n{}\n\nSTDERR\n{}",
            self.command.as_deref().unwrap_or("(CLI invocation)"), output.status, safe_stdout, self.stderr()))
    }
}

fn expected_prompt() -> String {
    env::var("RC_BDD_PROMPT").unwrap_or_else(|_| "tester@bngblaster:~$".to_owned()).trim().to_owned()
}

async fn invoke(world: &mut BddWorld, name: &str, args: Vec<OsString>) {
    let start = allure::now_ms();
    let result = timeout(Duration::from_secs(130), Command::new(BIN)
        .args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .kill_on_drop(true).output()).await;
    match result {
        Ok(Ok(output)) => {
            world.output = Some(output);
            world.record(name, start, true, "");
        }
        Ok(Err(_)) => world.record(name, start, false, "Cannot start router-connect"),
        Err(_) => world.record(name, start, false, "router-connect process deadline exceeded"),
    }
}

fn cli_args(args: &[&str]) -> Vec<OsString> {
    args.iter().copied().map(OsString::from).collect()
}

#[given("the router-connect executable")]
fn executable(w: &mut BddWorld) {
    w.check("Given the router-connect executable", std::path::Path::new(BIN).is_file(), "CLI executable missing");
}

#[given("the local SSH test account")]
fn local_account(w: &mut BddWorld) {
    let key = env::var_os("RC_BDD_KEY").map(PathBuf::from);
    let fp = env::var("RC_BDD_FINGERPRINT").ok();
    let valid = env::var("RC_BDD_LIVE").ok().as_deref() == Some("1")
        && key.as_ref().is_some_and(|p| p.is_file())
        && fp.as_ref().is_some_and(|s| s.starts_with("SHA256:") && s != BAD_FP);
    w.check("Given the local SSH test account", valid,
        "Set RC_BDD_LIVE=1, RC_BDD_KEY and independently verified RC_BDD_FINGERPRINT");
    w.key = key;
    w.fingerprint = fp;
}

#[given("an embedded SSH mock server")]
async fn embedded_mock(w: &mut BddWorld) {
    let start = allure::now_ms();
    match mock_ssh::MockServer::start().await {
        Ok(server) => {
            w.key = Some(server.key_path().to_path_buf());
            w.fingerprint = Some(server.fingerprint().to_owned());
            w.mock = Some(server);
            w.record("Given an embedded SSH mock server", start, true, "");
        }
        Err(_) => w.record("Given an embedded SSH mock server", start, false, "Cannot start embedded mock SSH server"),
    }
}

#[when("I request help")]
async fn help(w: &mut BddWorld) { invoke(w, "When I request help", cli_args(&["--help"])).await; }

#[when("I request the version")]
async fn version(w: &mut BddWorld) { invoke(w, "When I request the version", cli_args(&["--version"])).await; }

#[when("I request a key passphrase without a key")]
async fn passphrase_without_key(w: &mut BddWorld) {
    invoke(w, "When I request a key passphrase without a key", cli_args(&[
        "--host", "127.0.0.1", "--username", "tester", "--fingerprint", BAD_FP, "--key-passphrase",
    ])).await;
}

#[when(regex = r#"^I execute "(.+)" with idle timeout (\d+) ms$"#)]
async fn execute(w: &mut BddWorld, command: String, idle_ms: u64) {
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend([OsString::from("--command"), OsString::from(command.as_str()),
        OsString::from("--idle-ms"), OsString::from(idle_ms.to_string())]);
    w.command = Some(command.clone());
    invoke(w, &format!("When I execute {command} (idle {idle_ms} ms)"), args).await;
}

#[when("I connect with an incorrect host fingerprint")]
async fn bad_fp(w: &mut BddWorld) {
    let args = w.ssh_args(w.key.as_ref().unwrap(), BAD_FP);
    invoke(w, "When I connect with an incorrect host fingerprint", args).await;
}

#[when("I connect with a missing private key")]
async fn missing_key(w: &mut BddWorld) {
    let path = env::temp_dir().join(format!("router-connect-missing-{}", Uuid::new_v4()));
    let args = w.ssh_args(&path, w.fingerprint.as_deref().unwrap());
    invoke(w, "When I connect with a missing private key", args).await;
}

#[then("the process succeeds")]
fn success(w: &mut BddWorld) { w.check("Then the process succeeds", w.succeeded(), "Expected zero exit status"); }
#[then("the process fails")]
fn failure(w: &mut BddWorld) { w.check("Then the process fails", w.failed(), "Expected nonzero exit status"); }

#[then(regex = r#"^stdout contains "(.+)"$"#)]
fn stdout_contains(w: &mut BddWorld, expected: String) {
    w.check(&format!("Then stdout contains {expected}"), w.stdout().contains(&expected), "Expected text missing from stdout");
}
#[then(regex = r#"^stderr contains "(.+)"$"#)]
fn stderr_contains(w: &mut BddWorld, expected: String) {
    w.check(&format!("Then stderr contains {expected}"), w.stderr().contains(&expected), "Expected text missing from stderr");
}
#[then("SSH authentication succeeded")]
fn authenticated(w: &mut BddWorld) { w.check("Then SSH authentication succeeded", w.stderr().contains(LOGIN_OK), "SSH authentication marker missing"); }
#[then("SSH authentication did not succeed")]
fn not_authenticated(w: &mut BddWorld) { w.check("Then SSH authentication did not succeed", !w.stderr().contains(LOGIN_OK), "Unexpected SSH authentication marker"); }
#[then("no SSH password was requested")]
fn no_password(w: &mut BddWorld) { w.check("Then no SSH password was requested", !w.stderr().contains("SSH password:") && !w.stdout().contains("SSH password:"), "Unexpected password prompt"); }

#[then("the command echo is present")]
fn echo(w: &mut BddWorld) {
    w.check("Then the command echo is present", w.command.is_some() && w.command_lines().first().map(String::as_str) == w.command.as_deref(), "Expected command echo missing");
}
#[then(regex = r#"^the command output contains line "(.+)"$"#)]
fn line_present(w: &mut BddWorld, line: String) {
    w.check(&format!("Then the command output contains line {line}"), w.payload_lines().contains(&line), "Expected payload line missing");
}
#[then(regex = r#"^the command output does not contain line "(.+)"$"#)]
fn line_absent(w: &mut BddWorld, line: String) {
    w.check(&format!("Then the command output does not contain line {line}"), !w.payload_lines().contains(&line), "Unexpected payload line present");
}
#[then("the capture ended on idle")]
fn ended_on_idle(w: &mut BddWorld) { w.check("Then the capture ended on idle", w.stdout().contains("--- command stream (Idle,"), "Expected idle completion"); }
#[then("the final shell prompt is present")]
fn prompt_present(w: &mut BddWorld) { w.check("Then the final shell prompt is present", w.command_lines().last() == Some(&w.expected_prompt()), "Expected prompt missing"); }
#[then("the final shell prompt is absent")]
fn prompt_absent(w: &mut BddWorld) { w.check("Then the final shell prompt is absent", !w.command_lines().is_empty() && w.command_lines().last() != Some(&w.expected_prompt()), "Unexpected prompt or missing stream"); }
#[then("the command payload is empty")]
fn empty_payload(w: &mut BddWorld) { w.check("Then the command payload is empty", w.payload_lines().is_empty(), "Unexpected command payload"); }

#[given(regex = r#"^terminal fixture "(.+)"$"#)]
fn terminal_fixture(w: &mut BddWorld, name: String) {
    w.terminal_fixture = terminal_fixtures::fixture(&name);
    w.check(&format!("Given terminal fixture {name}"), w.terminal_fixture.is_some(), "Unknown terminal fixture");
}

#[when(regex = r"^I normalize the fixture in chunks of (\d+) bytes$")]
fn normalize_fixture(w: &mut BddWorld, size: usize) {
    let start = allure::now_ms();
    let mut parser = TerminalParser::new();
    let f = w.terminal_fixture.expect("Missing terminal fixture");
    assert!(size > 0);
    let result = f.raw.chunks(size).try_for_each(|chunk| parser.push(chunk))
        .and_then(|_| parser.finish());
    w.terminal = Some(parser);
    w.record(&format!("When I normalize the fixture in chunks of {size} bytes"), start,
        result.is_ok(), "Terminal normalization failed");
}

#[then("the normalized terminal output matches the fixture")]
fn normalized_matches(w: &mut BddWorld) {
    let ok = w.terminal.as_ref().unwrap().text() == w.terminal_fixture.unwrap().expected;
    w.check("Then the normalized terminal output matches the fixture", ok, "Normalized terminal output differs");
}

#[then("the raw terminal bytes remain unchanged")]
fn raw_unchanged(w: &mut BddWorld) {
    let ok = w.terminal.as_ref().unwrap().raw() == w.terminal_fixture.unwrap().raw;
    w.check("Then the raw terminal bytes remain unchanged", ok, "Raw terminal bytes differ");
}

#[when("I request Linux prompt discovery via the CLI")]
async fn cli_prompt_discovery(w: &mut BddWorld) {
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend(cli_args(&["--discover-prompt", "linux"]));
    invoke(w, "When I request Linux prompt discovery via the CLI", args).await;
}

#[when(regex = r#"^I discover the prompt using "(.+)"$"#)]
async fn discover_prompt_step(w: &mut BddWorld, profile: String) {
    let start = allure::now_ms();
    if w.prompt_transport.is_none() {
        let mock = w.mock.as_ref().expect("Missing embedded SSH fixture");
        let config = ConnectConfig {
            host: "127.0.0.1".into(), port: mock.port(), username: "tester".into(),
            host_fingerprints: vec![mock.fingerprint().into()], connect_timeout: Duration::from_secs(5),
            terminal: "vt100".into(), columns: 200, rows: 80,
        };
        let auth = AuthMethod::Password(mock.password().to_owned());
        match CliTransport::connect_with_auth(config, auth).await {
            Ok(cli) => w.prompt_transport = Some(cli),
            Err(_) => {
                w.record("When I connect for prompt discovery", start, false, "Cannot connect to embedded SSH fixture");
                return;
            }
        }
    }
    let driver: &dyn PromptProfile = match profile.as_str() {
        "linux" => &LinuxPrompt,
        "network-cli" => &NetworkCliPrompt,
        "junos" => &JunosPrompt,
        _ => panic!("Unknown prompt profile"),
    };
    w.prompt_capture = None;
    w.prompt_error = None;
    match w.prompt_tracker.discover(w.prompt_transport.as_mut().unwrap(), driver, DiscoveryOptions {
        quiet_period: Duration::from_millis(150),
        timeout: Duration::from_secs(3),
        ..Default::default()
    }).await {
        Ok(result) => w.prompt_capture = Some(result),
        Err(error) => w.prompt_error = Some(error.to_string()),
    }
    // A negative discovery outcome is asserted in a Then step.
    w.record(&format!("When I discover the prompt using {profile}"), start, true, "");
}

#[when(regex = r#"^I send mock transition "(.+)"$"#)]
async fn prompt_transition(w: &mut BddWorld, command: String) {
    let start = allure::now_ms();
    w.prompt_tracker.invalidate();
    w.prompt_capture = None;
    w.prompt_error = None;
    let result = w.prompt_transport.as_mut().expect("Missing SSH session")
        .write(format!("{command}\n").as_bytes(), Duration::from_secs(5)).await;
    w.record(&format!("When I send mock transition {command}"), start, result.is_ok(), "Mock transition write failed");
}

#[then(regex = r#"^the learned prompt is "(.+)"$"#)]
fn learned_prompt(w: &mut BddWorld, expected: String) {
    let ok = w.prompt_tracker.current().is_some_and(|p| p.text() == expected.as_str())
        && w.prompt_error.is_none();
    w.check(&format!("Then the learned prompt is {expected}"), ok, "Learned prompt differs or discovery failed");
}

#[then("a fresh probe confirmed the prompt")]
fn confirmed_prompt(w: &mut BddWorld) {
    let ok = w.prompt_capture.as_ref().is_some_and(|report|
        !report.initial.raw().is_empty() && !report.confirmation.raw().is_empty()
            && w.prompt_tracker.detect(&report.initial) && w.prompt_tracker.detect(&report.confirmation));
    w.check("Then a fresh probe confirmed the prompt", ok, "No independent confirmed prompt capture");
}

#[then(regex = r#"^active line "(.+)" is not a detected prompt$"#)]
fn rejected_line(w: &mut BddWorld, line: String) {
    let mut parser = TerminalParser::new();
    parser.push(line.as_bytes()).unwrap();
    let ok = w.prompt_tracker.current().is_some() && !w.prompt_tracker.detect(&parser);
    w.check("Then the active line is not a detected prompt", ok, "Unexpected prompt match");
}

#[then("a completed output line containing the prompt is not a match")]
fn rejected_completed_line(w: &mut BddWorld) {
    let mut parser = TerminalParser::new();
    let text = format!("{}\r\nadditional output", w.prompt_tracker.current().unwrap().text());
    parser.push(text.as_bytes()).unwrap();
    w.check("Then a completed output line containing the prompt is not a match",
        !w.prompt_tracker.detect(&parser), "Matched historical output instead of active line");
}

#[then(regex = r#"^prompt discovery fails with "(.+)"$"#)]
fn discovery_failed(w: &mut BddWorld, expected: String) {
    let ok = w.prompt_error.as_ref().is_some_and(|error| error.contains(&expected));
    w.check("Then prompt discovery fails with the expected error", ok, "Unexpected discovery result");
}

#[then("no prompt is learned")]
fn no_learned_prompt(w: &mut BddWorld) {
    w.check("Then no prompt is learned", w.prompt_tracker.current().is_none(), "Unexpected learned identity");
}

#[when(regex = r#"^I run the echo diagnostic for "(.+)" with policy "(.+)" layout "(.+)" and echo timeout (\d+) ms$"#)]
async fn cli_echo_diagnostic(w: &mut BddWorld, command: String, policy: String, layout: String, echo_timeout: u64) {
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend(cli_args(&["--verify-echo", "linux", "--command", &command,
        "--echo-policy", &policy, "--echo-timeout-ms", &echo_timeout.to_string(),
        "--idle-ms", "300", "--prompt-quiet-ms", "150"]));
    if layout == "prefixed" { args.push("--echo-with-prompt".into()); }
    else { assert_eq!(layout, "bare"); }
    w.command = Some(command.clone());
    invoke(w, &format!("When I run echo diagnostic for {command}"), args).await;
}

// Do not use the older raw CLI helper: it removes the echo itself. Here the
// assertions inspect precisely the production CLI's derived normalized view.
#[then(regex = r#"^normalized command stream contains line "(.+)" exactly (\d+) times$"#)]
fn normalized_line_count(w: &mut BddWorld, expected: String, count: usize) {
    let stdout = w.stdout();
    let stream = stdout.split_once("--- normalized command stream (")
        .and_then(|(_, rest)| rest.split_once('\n')).map(|(_, body)| body);
    let ok = stream.is_some_and(|body| body.lines().filter(|line| *line == expected.as_str()).count() == count);
    w.check(&format!("Then normalized command stream contains {expected} exactly {count} times"),
        ok, "Normalized stream missing or unexpected exact line count");
}

#[when(regex = r#"^I execute command "(.+)" in "(.+)" mode with idle (\d+) ms timeout (\d+) s echo policy "(.+)" and echo timeout (\d+) ms$"#)]
async fn cli_command_engine(w: &mut BddWorld, command: String, mode: String, idle: u64,
    timeout_secs: u64, policy: String, echo_timeout: u64) {
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend(cli_args(&["--execute", "linux", "--command", &command,
        "--completion", &mode, "--idle-ms", &idle.to_string(), "--timeout", &timeout_secs.to_string(),
        "--echo-policy", &policy, "--echo-timeout-ms", &echo_timeout.to_string(),
        "--prompt-quiet-ms", "150", "--hybrid-quiet-ms", "200"]));
    w.command = Some(command.clone());
    invoke(w, &format!("When I execute {command} in {mode} mode"), args).await;
}

#[then(regex = r#"^command payload contains line "(.+)" exactly (\d+) times$"#)]
fn command_payload_line_count(w: &mut BddWorld, expected: String, count: usize) {
    let stdout = w.stdout();
    let stream = stdout.split_once("--- command payload (")
        .and_then(|(_, rest)| rest.split_once('\n')).map(|(_, body)| body);
    let ok = stream.is_some_and(|body| body.lines().filter(|line| *line == expected.as_str()).count() == count);
    w.check(&format!("Then command payload contains {expected} exactly {count} times"),
        ok, "Command payload missing or unexpected exact line count");
}

#[given(regex = r#"^a vendor SSH fixture "(.+)"$"#)]
async fn vendor_fixture(w: &mut BddWorld, name: String) {
    use mock_ssh::MockVendor::*;
    let kind = match name.as_str() {
        "linux" => Linux, "jump" => Jump, "eos" => Eos, "ios" => Ios, "junos" => Junos,
        "frr" => Frr, "sonic" => Sonic, "zebra-rs" => ZebraRs, "zebra-rejected" => ZebraRsModeRejected,
        "zebra-unstable" => ZebraRsModeUnstable, "zebra-wrong-host" => ZebraRsModeWrongHost, "eos-rejected" => EosRejected,
        "eos-config" => EosConfig, "eos-timeout" => EosTimeout,
        _ => panic!("Unknown vendor fixture"),
    };
    let start = allure::now_ms();
    match mock_ssh::MockServer::start_vendor(kind).await {
        Ok(server) => {
            w.key = Some(server.key_path().to_path_buf());
            w.fingerprint = Some(server.fingerprint().to_owned());
            w.mock = Some(server);
            w.record(&format!("Given vendor SSH fixture {name}"), start, true, "");
        }
        Err(_) => w.record("Given vendor SSH fixture", start, false, "Cannot start vendor mock SSH server"),
    }
}

#[when(regex = r#"^I execute vendor "(.+)" with preparation (enabled|disabled) and columns (\d+)$"#)]
async fn execute_vendor(w: &mut BddWorld, vendor: String, preparation: String, columns: u32) {
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend(cli_args(&["--execute", &vendor, "--command", "show vendor status",
        "--columns", &columns.to_string(), "--timeout", "2", "--prompt-quiet-ms", "150",
        "--hybrid-quiet-ms", "200"]));
    if preparation == "enabled" { args.push("--prepare".into()); }
    w.command = Some("show vendor status".into());
    invoke(w, &format!("When I execute vendor {vendor} with preparation {preparation}"), args).await;
}

#[then(regex = r#"^mock command "(.+)" was (sent|not sent)$"#)]
fn mock_command_observed(w: &mut BddWorld, command: String, action: String) {
    let observed = w.mock.as_ref().expect("Missing vendor mock").commands().contains(&command);
    w.check(&format!("Then mock command {command} was {action}"),
        observed == (action == "sent"), "Unexpected vendor command sequence");
}

#[given("the local Zebra-RS SSH lab")]
fn zebra_lab(w: &mut BddWorld) {
    let key = env::var_os("RC_BDD_ZEBRA_KEY").map(PathBuf::from);
    let fp = env::var("RC_BDD_ZEBRA_FINGERPRINT").ok();
    let valid = env::var("RC_BDD_ZEBRA_RS").ok().as_deref() == Some("1")
        && key.as_ref().is_some_and(|p| p.is_file())
        && fp.as_ref().is_some_and(|s| s.starts_with("SHA256:") && s != BAD_FP);
    w.check("Given the local Zebra-RS SSH lab", valid,
        "Set RC_BDD_ZEBRA_RS=1, RC_BDD_ZEBRA_KEY and verified RC_BDD_ZEBRA_FINGERPRINT");
    w.key = key;
    w.fingerprint = fp;
}

#[when(regex = r#"^I execute Zebra-RS command "(.+)" with (\d+) PTY rows$"#)]
async fn execute_zebra(w: &mut BddWorld, command: String, rows: u32) {
    // All live commands are fixed, read-only tests on loopback.
    assert!(matches!(command.as_str(), "show ip route" | "show invalid-command"));
    assert!(matches!(rows, 5 | 80));
    let live = w.mock.is_none();
    assert!(!live || env::var("RC_BDD_ZEBRA_RS").ok().as_deref() == Some("1"));
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    if live { args.extend(cli_args(&["--port", "2222"])); }
    let limit = if rows == 5 && !live { "2" } else { "5" };
    let columns = if rows == 5 { "80" } else { "200" };
    args.extend(cli_args(&["--execute", "zebra-rs", "--completion", "hybrid",
        "--command", &command, "--columns", columns, "--rows", &rows.to_string(),
        "--timeout", limit, "--hybrid-quiet-ms", "300"]));
    w.command = Some(command.clone());
    invoke(w, &format!("When I execute Zebra-RS command {command}"), args).await;
}

#[then(regex = r#"^command payload has a line starting with "(.+)"$"#)]
fn payload_prefix(w: &mut BddWorld, prefix: String) {
    let stdout = w.stdout();
    let found = stdout.split_once("--- command payload (")
        .and_then(|(_, rest)| rest.split_once('\n'))
        .is_some_and(|(_, payload)| payload.lines().any(|line| line.starts_with(&prefix)));
    w.check("Then command payload contains expected prefix", found, "Payload prefix missing");
}

#[when(regex = r#"^I execute paged Zebra-RS command "(.+)" with (\d+) PTY rows and max (\d+) advances$"#)]
async fn execute_paged_zebra(w: &mut BddWorld, command: String, rows: u32, max: u32) {
    let live = w.mock.is_none();
    assert!(matches!(rows, 5 | 80));
    assert!(command == "show ip route" || (!live && matches!(command.as_str(), "show literal-colon" | "show auto-end")));
    assert!(!live || env::var("RC_BDD_ZEBRA_RS").ok().as_deref() == Some("1"));
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    if live { args.extend(cli_args(&["--port", "2222"])); }
    let columns = if rows == 5 { "80" } else { "200" };
    args.extend(cli_args(&["--execute", "zebra-rs", "--completion", "hybrid", "--pager",
        "--pager-max-advances", &max.to_string(), "--command", &command,
        "--columns", columns, "--rows", &rows.to_string(), "--timeout", "8"]));
    w.command = Some(command.clone());
    invoke(w, &format!("When I execute paged Zebra-RS command {command}"), args).await;
}

#[then(regex = r#"^pager sent (\d+) spaces and (\d+) quits$"#)]
fn pager_input_count(w: &mut BddWorld, spaces: usize, quits: usize) {
    let mut expected = vec![b' '; spaces];
    expected.extend(vec![b'q'; quits]);
    let observed = w.mock.as_ref().expect("Mock required").pager_inputs();
    w.check("Then only expected pager bytes were sent", observed == expected, "Unexpected pager bytes");
}

#[then(regex = r#"^pager advanced at least (\d+) times$"#)]
fn pager_advanced(w: &mut BddWorld, minimum: u32) {
    let stdout = w.stdout();
    let count = stdout.lines().find_map(|line| line.strip_prefix("Pager advances: "))
        .and_then(|n| n.parse::<u32>().ok());
    w.check("Then pager advanced", count.is_some_and(|n| n >= minimum), "Pager did not advance");
}

#[when("I execute a Zebra-RS configuration mode cycle")]
async fn mode_cycle(w: &mut BddWorld) {
    let live = w.mock.is_none();
    assert!(!live || env::var("RC_BDD_ZEBRA_RS").ok().as_deref() == Some("1"));
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    if live { args.extend(cli_args(&["--port", "2222"])); }
    args.extend(cli_args(&["--execute", "zebra-rs", "--enter-config", "--exit-config",
        "--command", "show", "--completion", "hybrid", "--timeout", "4", "--prompt-quiet-ms", "200"]));
    w.command = Some("show".into());
    invoke(w, "When I execute a Zebra-RS configuration mode cycle", args).await;
}

#[when(regex = r#"^I run jump command "(.+)" expecting "(.+)" and return with "(.+)"$"#)]
async fn jump_cycle(w: &mut BddWorld, jump: String, prompt: String, return_command: String) {
    assert!(w.mock.is_some(), "embedded fixture required");
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    args.extend(cli_args(&["--execute", "linux", "--jump-command", &jump,
        "--jump-vendor", "zebra-rs", "--jump-prompt", &prompt,
        "--jump-return-command", &return_command, "--command", "show ip route",
        "--completion", "hybrid", "--timeout", "2", "--prompt-quiet-ms", "150",
        "--hybrid-quiet-ms", "200"]));
    w.command = Some("show ip route".into());
    invoke(w, "When I run a jump context cycle", args).await;
}

#[then(regex = r#"^mock command sequence equals "([^"]*)"$"#)]
fn mock_command_sequence(w: &mut BddWorld, sequence: String) {
    let observed = w.mock.as_ref().expect("Mock required").commands().join("|");
    w.check("Then mock command sequence matches, including blank probes",
        observed == sequence, "Unexpected mock input order");
}

#[given("the local Linux to Zebra-RS SSH jump lab")]
fn real_jump_lab(w: &mut BddWorld) {
    let key = env::var_os("RC_BDD_JUMP_KEY").map(PathBuf::from);
    let fp = env::var("RC_BDD_JUMP_FINGERPRINT").ok();
    let valid = env::var("RC_BDD_JUMP").ok().as_deref() == Some("1")
        && key.as_ref().is_some_and(|p| p.is_file())
        && fp.as_ref().is_some_and(|s| s.starts_with("SHA256:") && s != BAD_FP);
    w.check("Given the local Linux to Zebra-RS SSH jump lab", valid,
        "Set RC_BDD_JUMP=1, RC_BDD_JUMP_KEY and verified RC_BDD_JUMP_FINGERPRINT (outer Linux host)");
    w.key = key;
    w.fingerprint = fp;
}

#[when("I execute the real Zebra-RS jump round trip")]
async fn real_jump_cycle(w: &mut BddWorld) {
    assert!(w.mock.is_none() && env::var("RC_BDD_JUMP").ok().as_deref() == Some("1"));
    let mut args = w.ssh_args(w.key.as_ref().unwrap(), w.fingerprint.as_deref().unwrap());
    // Fixed local lab contract. The nested SSH client's own config verifies
    // the target's host key and uses its dedicated preauthorized private key.
    args.extend(cli_args(&["--execute", "linux", "--completion", "hybrid",
        "--jump-command", "ssh -tt -F ~/.ssh/zebra-jump.conf zebra-hop",
        "--jump-vendor", "zebra-rs", "--jump-prompt", "zebra-lab>",
        "--jump-return-command", "exit", "--command", "show ip route",
        "--timeout", "15", "--columns", "200", "--rows", "80"]));
    w.command = Some("show ip route".into());
    invoke(w, "When I execute the real Zebra-RS jump round trip", args).await;
}

#[then("the real jump and return are confirmed in order")]
fn real_jump_confirmed(w: &mut BddWorld) {
    let stdout = w.stdout();
    let parent = expected_prompt();
    let enter = format!("Context transition: {parent} -> zebra-lab>\nContext transition outcome: Confirmed\nContext transition completion: PromptAndIdle\nContext session state: Ready\nContext depth: 2\nActive vendor: zebra-rs\nConfirmed context prompt: zebra-lab>");
    let leave = format!("Context transition: zebra-lab> -> {parent}\nContext transition outcome: Confirmed\nContext transition completion: PromptAndIdle\nContext session state: Ready\nContext depth: 1\nActive vendor: linux\nConfirmed context prompt: {parent}");
    let ordered = stdout.split_once("--- command payload (")
        .is_some_and(|(before, after)| before.contains(enter.as_str())
            && after.contains(leave.as_str())
            && after.trim_end().ends_with(leave.as_str()));
    let transitions = stdout.lines().filter(|line| line.starts_with("Context transition: ")).count();
    let outer_logins = w.stderr().matches(LOGIN_OK).count();
    w.check("Then enter and return are confirmed in order with restored Linux state",
        ordered && transitions == 2 && outer_logins == 1,
        "Expected two ordered context confirmations and one outer SSH authentication");
}

#[then("the nested routing payload is complete and clean")]
fn real_jump_payload(w: &mut BddWorld) {
    let stdout = w.stdout();
    let parent = expected_prompt();
    let valid = stdout.split_once("--- command payload (")
        .and_then(|(_, rest)| rest.split_once('\n'))
        .and_then(|(_, body)| body.split_once("\nContext transition: "))
        .is_some_and(|(body, _)| {
            let lines: Vec<&str> = body.lines().collect();
            let prefixes = ["Codes: K - kernel", "K  *> 0.0.0.0/0",
                "C  *> 127.0.0.0/8", "C  *> 172.17.0.0/16"];
            prefixes.iter().all(|prefix| lines.iter().any(|line| line.starts_with(*prefix)))
                && !lines.iter().any(|line| matches!(line.trim(), "show ip route" | "zebra-lab>" | ":" | "(END)")
                    || line.trim() == parent.as_str())
        });
    w.check("Then nested routing payload contains the lab routes without echo, prompt or pager markers",
        valid, "Incomplete or contaminated nested route payload");
}

#[given("the embedded concurrent SSH fixture suite")]
fn concurrent_fixture_suite(w: &mut BddWorld) {
    w.check("Given the embedded concurrent SSH fixture suite",
        w.mock.is_none(), "Concurrency scenarios own separate fixtures");
}

#[when(regex = r#"^I run the concurrent session case "(.+)"$"#)]
async fn concurrent_session_case(w: &mut BddWorld, case: String) {
    let start = allure::now_ms();
    w.concurrency_result = Some(concurrency::run_case(&case).await.map_err(|error| error.to_string()));
    w.record(&format!("When I run concurrent session case {case}"), start, true, "");
}

#[then("the concurrent session contract holds")]
fn concurrent_contract(w: &mut BddWorld) {
    let error = match w.concurrency_result.as_ref() {
        Some(Ok(())) => String::new(),
        Some(Err(error)) => error.clone(),
        None => "Concurrent case did not run".into(),
    };
    w.check("Then the concurrent session contract holds", error.is_empty(), &error);
}

#[given("the embedded persistent SSH fixture suite")]
fn persistent_fixture_suite(w: &mut BddWorld) {
    w.check("Given the embedded persistent SSH fixture suite",
        w.mock.is_none(), "Persistent scenarios own separate fixtures");
}

#[when(regex = r#"^I run the persistent session case "(.+)"$"#)]
async fn persistent_session_case(w: &mut BddWorld, case: String) {
    let start = allure::now_ms();
    w.persistent_result = Some(persistent::run_case(&case).await.map_err(|error| error.to_string()));
    w.record(&format!("When I run persistent session case {case}"), start, true, "");
}

#[then("the persistent session contract holds")]
fn persistent_contract(w: &mut BddWorld) {
    let error = match w.persistent_result.as_ref() {
        Some(Ok(())) => String::new(),
        Some(Err(error)) => error.clone(),
        None => "Persistent case did not run".into(),
    };
    w.check("Then the persistent session contract holds", error.is_empty(), &error);
}

#[given("the embedded dialog fixture suite")]
fn dialog_fixture_suite(w: &mut BddWorld) {
    w.check("Given the embedded dialog fixture suite", w.mock.is_none(), "Dialog scenarios own separate fixtures");
}

#[when(regex = r#"^I run the dialog case "(.+)"$"#)]
async fn dialog_case(w: &mut BddWorld, case: String) {
    let start = allure::now_ms();
    w.dialog_result = Some(dialog::run_case(&case).await.map_err(|error| error.to_string()));
    w.record(&format!("When I run dialog case {case}"), start, true, "");
}

#[then("the dialog contract holds")]
fn dialog_contract(w: &mut BddWorld) {
    let error = match w.dialog_result.as_ref() {
        Some(Ok(())) => String::new(),
        Some(Err(error)) => error.clone(),
        None => "Dialog case did not run".into(),
    };
    w.check("Then the dialog contract holds", error.is_empty(), &error);
}

#[given("the embedded release fixture suite")]
fn release_fixture_suite(w: &mut BddWorld) {
    w.check("Given the embedded release fixture suite", w.mock.is_none(), "Release scenarios own separate fixtures");
}

#[when(regex = r#"^I run the release case "(.+)"$"#)]
async fn release_case(w: &mut BddWorld, case: String) {
    let start = allure::now_ms();
    w.release_result = Some(release::run_case(&case).await.map_err(|error| error.to_string()));
    w.record(&format!("When I run release case {case}"), start, true, "");
}

#[then("the release contract holds")]
fn release_contract(w: &mut BddWorld) {
    let error = match w.release_result.as_ref() {
        Some(Ok(())) => String::new(),
        Some(Err(error)) => error.clone(),
        None => "Release case did not run".into(),
    };
    w.check("Then the release contract holds", error.is_empty(), &error);
}

#[tokio::main]
async fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let live = env::var("RC_BDD_LIVE").ok().as_deref() == Some("1");
    let zebra = env::var("RC_BDD_ZEBRA_RS").ok().as_deref() == Some("1");
    let jump = env::var("RC_BDD_JUMP").ok().as_deref() == Some("1");
    assert!((live as u8 + zebra as u8 + jump as u8) <= 1,
        "Select at most one live lab: Linux, Zebra-RS or jump host");
    let features = root.join(if jump { "tests/features_jump" }
        else if zebra { "tests/features_zebra_rs" }
        else if live { "tests/features" } else { "tests/features/offline" });
    let reports = env::var_os("RC_BDD_ALLURE_DIR").map(PathBuf::from)
        .unwrap_or_else(|| root.join("allure-results"));
    let include_transcripts = env::var("RC_BDD_NO_TRANSCRIPTS").ok().as_deref() != Some("1");
    fs_ready(&reports);
    BddWorld::cucumber()
        .max_concurrent_scenarios(1)
        .after(move |feature, _rule, scenario, event, world| {
            let reports = reports.clone();
            async move {
                let mut world = world;
                if let Some(w) = world.as_deref_mut() {
                    if let Some(cli) = w.prompt_transport.take() {
                        let _ = cli.disconnect(Duration::from_secs(5)).await;
                    }
                    if let Some(server) = w.mock.take() { server.stop().await.expect("Mock SSH cleanup failed"); }
                }
                let status = match event {
                    ScenarioFinished::StepPassed => "passed",
                    ScenarioFinished::StepSkipped => "failed", // fail_on_skipped is enabled
                    _ => "failed",
                };
                let fallback = BddWorld::default();
                let w = world.as_deref().unwrap_or(&fallback);
                let mut tags: Vec<&str> = feature.tags.iter().map(String::as_str).collect();
                tags.extend(scenario.tags.iter().map(String::as_str));
                allure::write(&reports, allure::ResultData {
                    feature: &feature.name, scenario: &scenario.name, tags, status,
                    message: if w.failure.is_empty() && status != "passed" {"Scenario did not finish successfully"} else {&w.failure},
                    start: if w.start == 0 {allure::now_ms()} else {w.start},
                    steps: &w.steps, transcript: if include_transcripts { w.transcript() } else { None },
                }).expect("Cannot write Allure result");
            }.boxed_local()
        })
        .fail_on_skipped()
        .run_and_exit(features)
        .await;
}

fn fs_ready(path: &std::path::Path) { std::fs::create_dir_all(path).expect("Cannot create allure-results"); }
