mod mock_ssh;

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
    // The production Terminal Parser is deliberately NOT implemented here.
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
            stdout.find("--- command stream (").map(|i| &stdout[i..]).unwrap_or("")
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

#[tokio::main]
async fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let live = env::var("RC_BDD_LIVE").ok().as_deref() == Some("1");
    let features = root.join(if live {"tests/features"} else {"tests/features/offline"});
    let reports = root.join("allure-results");
    fs_ready(&reports);
    BddWorld::cucumber()
        .max_concurrent_scenarios(1)
        .after(move |feature, _rule, scenario, event, world| {
            let reports = reports.clone();
            async move {
                let mut world = world;
                if let Some(w) = world.as_deref_mut() {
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
                    steps: &w.steps, transcript: w.transcript(),
                }).expect("Cannot write Allure result");
            }.boxed_local()
        })
        .fail_on_skipped()
        .run_and_exit(features)
        .await;
}

fn fs_ready(path: &std::path::Path) { std::fs::create_dir_all(path).expect("Cannot create allure-results"); }
