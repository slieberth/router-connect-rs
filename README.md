# router-connect-rs — v1.2.0

## Live-Validated Platforms

| Vendor / Platform | Device / Network OS | Version | Lab Environment | Status |
| ----------------- | ----------------------- | ------- | --------------- | --------------- |
| Cisco | IOL · IOS XE | 26.02.1 | Cisco CML | ✅ Lab Validated |
| Arista | cEOS · EOS | 4.35.0F | Containerlab | ✅ Lab Validated |
| Linux | Ubuntu · Linux Shell | — | Linux VM | ✅ Lab Validated |
| Zebra-RS | Native Juniper-like CLI | 26.12.4 | Docker / Lab | ✅ Lab Validated |

**A Netmiko-inspired alternative for Rust.** Built for asynchronous multi-vendor
network CLI automation over SSH.

Asynchronous multi-vendor network CLI automation library and diagnostic CLI
written in Rust. It uses russh and Tokio to execute commands on authenticated
interactive SSH PTY sessions. The transport preserves data and extended-data
bytes; the command engine provides terminal normalization, confirmed prompt
discovery, echo verification/removal and prompt, timing or hybrid completion.

The CLI defaults to bounded idle-based raw capture. Prompt-aware command
execution and vendor preparation are explicitly opt-in. Command completion
describes stream framing, not device CLI success or a remote exit status.

## New in v1.2.0

- Explicit SSH keyboard-interactive password authentication: `--keyboard-interactive`
  or `CliTransport::connect_keyboard_interactive`.
- Explicit EOS privileged EXEC entry: `--enable` or `VendorSession::enter_privileged`.
- EOS global configuration-mode entry and exit, paging disable, and device
  error detection are live-qualified on cEOS 4.35.0F.
- Existing `AuthMethod` and `CliMode` enum variants and defaults are unchanged.
- MFA, separate enable passwords and nested configuration modes remain outside
  this qualification. Historical release sections below retain their original scope.

## Motivation and inspiration

**router-connect-rs** was developed to support Behavior-Driven Development
(BDD) and automated integration testing of Zebra-RS in a network automation
and test-execution environment. Zebra-RS is the primary reference platform
for real-device integration testing, alongside Ubuntu/OpenSSH.

The design is inspired by established network CLI automation libraries,
particularly Netmiko and Gnetcli, including their approaches to prompt
detection, command echo removal, timing/idle-based completion, vendor-specific
behavior and session management. The project is an independent Rust
implementation, not a port or fork of those libraries.

The objective is a reusable, asynchronous multi-vendor CLI automation
library, with an embedded SSH fixture enabling repeatable BDD tests without
external routers.

## Quick start

Build from the repository with its tracked lockfile:

```bash
cargo build --locked --release --bin router-connect
./target/release/router-connect --version
```

For the authorized local Linux lab, use a verified host fingerprint and the
existing lab key:

```bash
FINGERPRINT=$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')

./target/release/router-connect \
  --host 127.0.0.1 --username tester \
  --fingerprint "$FINGERPRINT" --key "$HOME/.ssh/bdd_lab_ed25519" \
  --execute linux --completion hybrid --command "whoami"
```

Omit `--key` to request the SSH password interactively. On other devices,
obtain the fingerprint independently from a trusted source; the local
host-key command above applies only to the local SSH server.

To consume the library from another Rust project, use the crates.io release
(`router-connect-rs = "1.1"`, available once published) or a tagged Git version:

```toml
[dependencies]
router-connect-rs = { git = "https://github.com/slieberth/router-connect-rs", tag = "v1.1.0" }
```

## Architecture

```mermaid
flowchart TD
    APP["Automation / BDD / Rust consumer"] --> REG["Persistent SessionRegistry"]
    APP --> BATCH["Concurrent SessionManager"]
    APP --> CLI["Diagnostic CLI"]
    REG --> V["VendorSession / Context Stack"]
    BATCH --> V
    CLI -- "prompt-aware" --> V
    CLI -- "raw diagnostic" --> SSH
    V --> E["Command Engine: Echo / Prompt / Timing / Pager / Dialog"]
    E --> T["Incremental Terminal Parser"]
    E --> SSH["CliTransport: russh + Tokio"]
    SSH --> TARGET["Linux / Zebra-RS / Other CLI"]
    SSH -. "offline regression" .-> MOCK["Embedded Rust SSH fixture"]
```

## Release documentation

- [v1.2.0 Arista EOS and keyboard-interactive authentication](docs/releases/v1.2.0.md)

- [v1.1.1 crates.io packaging](docs/releases/v1.1.1.md)
- [v1.1.0 Cisco IOS XE qualification and error detection](docs/releases/v1.1.0.md)
- [Initial stable release notes](docs/releases/v1.0.0.md)
- [Public API and security contract](docs/api-contract.md)
- [Release and qualification checklist](docs/release-checklist.md)
- [BDD test guide](tests/README.md)
- [Zebra-RS SSH integration lab](docs/zebra-rs-lab.md)

**Validation baseline:** v0.12.0 passed the locked release gate on the
Ubuntu ARM64 lab using rustc and Cargo 1.101.0: 100 offline BDD scenarios,
539 BDD steps, all native tests, one doctest, API documentation and an
optimized CLI build. This is the evidence from the validated predecessor;
the same gate and live regression must pass on the final 1.0.0 commit.
The crate is prepared for crates.io. Publication is a manual maintainer step;
no automatic deployment or publication is configured.

The detailed sections below document the development milestones and
retain historical examples and evidence. Use the 1.0 API contract for
current scope and guarantees.

### Release status

| Version | Milestone |
| --- | --- |
| 0.1.0 | Asynchronous SSH transport and password authentication |
| 0.1.1 | Public-key authentication and initial CLI BDD tests |
| 0.1.2 | Embedded Rust SSH server and stateful regression fixtures |
| 0.2.0 | Incremental terminal normalization |
| 0.3.0 | Prompt discovery and exact prompt detection |
| 0.4.0 | Echo verification and removal |
| 0.5.0 | Prompt, timing and hybrid command completion |
| 0.6.0 | Separate vendor drivers and opt-in session preparation |
| 0.6.1 | Native Zebra-RS profile, CLI error recognition and opt-in live BDD |
| 0.6.2 | Opt-in bounded pager continuation for Zebra-RS vt100 |
| 0.7.0 | Explicit CLI mode transitions and confirmed prompt renegotiation |
| 0.8.0 | Interactive jump-host context stack and verified real Zebra-RS redispatch |
| 0.9.0 | Bounded concurrent device sessions and structured results (validated) |
| 0.10.0 | Named persistent sessions, exclusive reuse and explicit reconnect (validated) |
| 0.11.0 | Ordered interactive CLI dialogs and sensitive response handling (validated) |
| 0.12.0 | Release hardening, API contract and CI gate (validated on ARM64) |
| 1.0.0 | Initial stable API and documented release qualification |
| 1.1.0 | Cisco IOL IOS XE 26.02.1 live qualification and strict CLI rejection detection (candidate) |
| 1.1.1 | crates.io package metadata; no functional changes |
| 1.2.0 | Keyboard-interactive authentication, explicit privileged mode, Arista EOS live qualification |

The default regression suite requires no external router. Manual interoperability
has been demonstrated with Ubuntu/OpenSSH and Zebra-RS 26.12.4. The earlier
Zebra-RS validation used the generic `network-cli` profile; v0.6.1 adds a
dedicated profile and automated live BDD scenarios for validation on the lab VM.

See [Zebra-RS SSH integration lab](docs/zebra-rs-lab.md) for reproduction,
observed results and current limitations.

## Build on the Linux lab VM

Current Rust stable via rustup, Cargo, C compiler and native build tools
(for aws-lc-rs). On Ubuntu, if missing:

    sudo apt install build-essential cmake pkg-config unzip
    rustc --version
    cargo --version
    cargo check --all-targets
    cargo test
    cargo build

Version selection: russh 0.67.1 with default features (aws-lc-rs and RSA support). Cargo will
generate Cargo.lock on first successful resolution; retain it in Git.
Run the full regression suite on the target build environment before releasing.
Earlier development stages were built and tested on the Ubuntu ARM64 lab VM;
see the live Zebra-RS results below and in the lab guide.

## Host authenticity

Pin one or more SHA256 host fingerprints independently verified on the target.
For a Linux target, from its trusted console, e.g.:

    sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub

Replace the example fingerprint below with the verified value. If the server
negotiates a different key, verify and supply that key's fingerprint as well
using another --fingerprint. Never trust a scan of an unverified network
connection alone. Host certificates, SSH agent, password+MFA and keyboard-interactive
authentication are not supported in 1.0. In-band CLI dialogs are separate from SSH keyboard-interactive authentication.

## Test 1 — Linux

    cargo run --bin router-connect -- \
        --host 192.168.1.100 --username sli \
        --fingerprint 'SHA256:REPLACE_WITH_VERIFIED_FINGERPRINT' \
        --command 'uname -a'

## Test 2 — Arista EOS (cEOS)

    cargo run --bin router-connect -- \
        --host 192.168.1.101 --username admin \
        --fingerprint 'SHA256:REPLACE_WITH_VERIFIED_FINGERPRINT' \
        --command 'show version'

Use the actual management addresses and login names. Password is requested
without terminal echo; do not put it in shell arguments. Omit --command to
test only session startup. A server with no initial output may reach the
read deadline. The CLI intentionally escapes terminal control characters.
Use short, read-only commands for this diagnostic. Idle capture is not
proof that a command completed; it may end during a pause, or time out.

## Public key authentication (0.1.1)

Use an existing private key whose public key is authorized for the target
account. Host key pinning remains mandatory and unchanged. The key stays
local; no automatic password fallback is performed:

    cargo run --bin router-connect -- \
        --host 127.0.0.1 --username tester \
        --fingerprint "$FINGERPRINT" \
        --key "$HOME/.ssh/YOUR_EXISTING_KEY" --command 'whoami'

For a passphrase-protected private key, add `--key-passphrase` to prompt without
terminal echo. Neither passwords nor passphrases belong in shell arguments
or source control. RSA authentication selects a server-advertised SHA-2 hash
or attempts SHA-256 if none was advertised; SHA-1 fallback is not used.
Omitting `--key` retains password authentication and the previous library entry
point `CliTransport::connect(config, password)`.

Validation for this change (on the lab VM):
- Run `cargo check --all-targets`, `cargo test`, and `cargo build`.
- Test with the authorized key; no SSH password prompt should appear.
- Test with an unauthorized or unreadable key; no password fallback should occur.
- Test a wrong host fingerprint; no authentication should be attempted.
- Retest the original password authentication path.
- If an encrypted key is available, test the passphrase prompt.

## Roadmap after 1.0

Native direct-tcpip ProxyJump, SSH agent/keyboard-interactive authentication,
additional live vendor verification, Python bindings and YAML integration
remain candidates for subsequent work. In-band CLI dialogs, jump contexts,
structured Rust results and persistent sessions are already implemented.

## Cisco IOS XE / CML IOL live qualification

The existing `ios` driver was exercised on Cisco IOL in Cisco Modeling Labs
2.11, running IOS XE 26.02.1. Maintainer-reported observations on Ubuntu
24.04.5 x86_64 (2027-01-01, v1.0.1 before the command-error fix):

| Command | Observed outcome | Command time |
| --- | --- | ---: |
| `show version` | IOS XE 26.02.1, verified echo, PromptAndIdle, Ready | 330 ms |
| `show ip interface brief` | Complete four-interface table, verified echo, PromptAndIdle, Ready | 351 ms |
| `show invalid-command` | IOS rejection correctly framed, but strict CLI returned exit 0 | 342 ms |

Both preparation commands (`terminal length 0` and `terminal width 200`)
were accepted, with the confirmed privileged prompt `R1#`. Actual terminal
settings read-back has not yet been verified. This is a limited
interoperability check, not qualification of all Cisco devices or commands.

To reproduce, use an authorized Cisco lab target with a reachable management
IP, a privileged SSH account, and an independently verified host fingerprint.
The CLI prompts for the password; no credentials belong in source control.

```bash
read -rp "IOL management IP: " IOL_IP
read -rp "Verified SHA256 host fingerprint: " FINGERPRINT
cargo build --locked --release --bin router-connect

./target/release/router-connect \
  --host "$IOL_IP" --username tester --fingerprint "$FINGERPRINT" \
  --execute ios --prepare --completion hybrid \
  --strict-device-errors --command "show version"

./target/release/router-connect \
  --host "$IOL_IP" --username tester --fingerprint "$FINGERPRINT" \
  --execute ios --prepare --completion hybrid \
  --strict-device-errors --command "show invalid-command"
echo "Exit code: $?"
```

The maintainer's live retests with the command-error fix passed on
2027-01-01 on the same Cisco IOL target:

| Command (strict mode) | Outcome | Command time |
| --- | --- | ---: |
| `show invalid-command` | Explicit device CLI error, exit 1; PromptAndIdle, verified echo, Ready | 349 ms |
| `show version` | Full output, IOS XE 26.02.1, exit 0; PromptAndIdle, verified echo, Ready | 331 ms |

The maintainer also reported a successful offline release gate on the fixed
v1.0.1 build before the 1.1.0 metadata bump. Locked checks must be repeated
on the final 1.1.0 candidate. Recognition is conservative and based on
known IOS diagnostic lines, not a remote POSIX exit status or universal
success check.
No automatic privilege or configuration-mode transitions are claimed.

## Release verification

Run on the release checkout before committing or tagging:

```bash
cargo check --all-targets  # refresh Cargo.lock after a version change
bash scripts/release-check.sh
```

Manual lab evidence collected during development:

- Ubuntu/OpenSSH: password and public-key authentication, PTY/raw capture and
  delayed output demonstrating the difference between idle and hybrid completion.
- Embedded SSH fixtures: offline regression coverage for authentication,
  stream fragmentation, terminal normalization, prompt/echo detection,
  timeouts and vendor preparation; rerun the suite for this release.
- Zebra-RS 26.12.4: public-key SSH, native router prompt, routing table,
  command echo removal, hybrid completion, device CLI rejection and pager
  timeout (see the [observed results](docs/zebra-rs-lab.md#observed-results)).
- Live Arista EOS, IOS, Junos, FRR and SONiC driver preparation are not claimed
  as validated by the Zebra-RS lab.

## BDD regression tests

See [tests/README.md](tests/README.md) for the Cucumber suite, opt-in SSH lab
scenarios and Allure reports. Offline tests run with `cargo test --test cucumber`.

## Incremental Terminal Parser (0.2.0)

The independent, synchronous parser consumes asynchronous SSH data chunks
without depending on an SSH implementation or vendor driver.

```rust
use router_connect_rs::TerminalParser;

let mut parser = TerminalParser::new();
parser.push(b"whoami\r\n\x1b[?2004")?;
parser.push(b"ltester\r\n\x1b[?2004htester@mock:~$ ")?;
assert_eq!(parser.text(), "whoami\ntester\ntester@mock:~$ ");
// Inspect the active line without copying completed command output:
assert_eq!(parser.current_line(), "tester@mock:~$ ");
// Only finalize when the captured stream is complete:
parser.finish()?;
// In a fallible caller returning TerminalError.
```

- Raw bytes are preserved independently of the normalized text.
- UTF-8 and ANSI control sequences may span arbitrary read chunks.
- CR, LF, BS, tabs, common horizontal cursor and erase-line commands are handled.
- SGR, bracketed paste mode markers and OSC content are removed from the view.
- Invalid UTF-8 is replaced, and incomplete/unsupported controls are counted.
- Configurable limits bound raw bytes, line columns and normalized text.
- This is a line-oriented parser, not a VT screen emulator. Unicode scalar
  columns are not grapheme or display widths; multi-row cursor updates are unsupported.
- Normalized data may still contain untrusted printable Unicode; it is not a
  security sanitizer. The raw diagnostic CLI is unchanged. Prompt detection,
  echo removal and completion policy are separate upcoming layers.

## Prompt Discovery & Detection (0.3.0)

The terminal parser is independent from prompt grammar. Choose the profile
explicitly; prompt syntax does not identify or authenticate an operating system.

- `vendors/linux.rs`: conventional Bash-style `user@host:path$` or `#`.
- `vendors/network_cli.rs`: EOS/FRR/IOS-like `hostname>`, `hostname#`,
  `hostname(config)#`, `hostname(config-if)#` (shared grammar, not full drivers).
- `vendors/junos.rs`: single-line Junos CLI `user@host>` or `user@host#`.
- Implement `PromptProfile` for alternative prompt syntax.

```rust
use router_connect_rs::{PromptTracker, DiscoveryOptions, vendors::linux::LinuxPrompt};

// cli is an authenticated CliTransport with unread shell startup output.
let mut tracker = PromptTracker::new();
let result = tracker.discover(&mut cli, &LinuxPrompt, DiscoveryOptions::default()).await?;
assert!(tracker.detect(&result.confirmation));
```

Discovery waits for a vendor-specific candidate on the active normalized line,
then requires a quiet period. The engine sends one configurable blank LF or CR
probe, collects a fresh stream and confirms exactly the same prompt. Both
captures are available in the successful result. Defaults: 300 ms quiet period
and a 10 s absolute deadline shared by both captures and the probe write.
The known identity is cleared before each attempt and stays invalid on failure.

Detection compares the entire active line with the learned prompt (ignoring
only trailing ASCII spaces/tabs). It does not match historical output lines,
foreign hostnames, different modes or incomplete terminal sequences.
The caller supplies a fresh parser for the current capture epoch.
A match is evidence, not proof of completion: output can reproduce an exact
prompt. A later Command Engine will combine echo, prompt and timing policies.

For a deliberately entered new CLI context: invalidate the tracker **before**
sending the transition, then call discover with the new profile and still-unread
transition output. Repeat after returning from the new context.
Only probe an authenticated CLI known to be idle and safe to receive a blank line;
never automatically probe a credential prompt, configuration dialogue or running
command. This release does not launch a jump SSH process, handle nested login,
manage a session stack or automatically change vendor profiles. It rejects
unexpected SSH extended-data events instead of mixing them into the PTY stream.
The CLI defaults to raw diagnostic mode. An independent opt-in discovery
command is available (incompatible with `--command`):
```bash
cargo run --bin router-connect -- \
  --host 127.0.0.1 --username tester --fingerprint "$FINGERPRINT" \
  --key "$HOME/.ssh/YOUR_EXISTING_KEY" --discover-prompt linux
```
Other profiles: `network-cli` and `junos`. Use `--prompt-quiet-ms` to adjust
the quiet interval or `--prompt-probe-cr` for CR instead of LF.

## Echo Verification & Removal (0.4.0)

Create one `EchoCapture` per command **after** confirming and consuming the
idle prompt and **before** sending exactly one command. It owns a fresh
incremental terminal parser. The first complete normalized LF-terminated line
is compared with the literal command. No substring search, whitespace trimming,
blank-line skipping or searching later output. The entire deciding SSH chunk
is retained, including any coalesced payload and prompt.

| Policy | On verified echo | On mismatch / missing line / timeout |
| --- | --- | --- |
| Required | Remove the first echo line | Gate rejected, all received text retained |
| Optional | Remove the first echo line | Gate accepted, all received text retained |
| Disabled | Never inspect or remove echo | Gate accepted immediately |

The default `EchoLayout::Bare` expects the command alone, because the prompt
has already been read. Explicitly configure
`EchoLayout::BareOrPromptPrefix(rendered_prompt)` to additionally accept the
exact previously confirmed rendered prompt (including its trailing spaces)
followed by the command. No implicit vendor-specific guess is made.

```rust
use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus};

let mut capture = EchoCapture::new("show version", EchoPolicy::Required, EchoLayout::Bare)?;
capture.push(b"show ver")?;
assert_eq!(capture.status(), EchoStatus::Pending);
capture.push(b"sion\r\nMock OS 1.0\r\nedge01# ")?;
assert_eq!(capture.status(), EchoStatus::Verified);
assert_eq!(capture.output(), "Mock OS 1.0\nedge01# ");
assert_eq!(capture.raw(), b"show version\r\nMock OS 1.0\r\nedge01# ");
// Continue pushing the command stream into the same capture until the
// caller's completion policy ends the capture. Never finalize per chunk.
capture.finish()?;
```

For asynchronous use, send the command once using CliTransport and then call
`capture.wait_for_echo(&mut cli, echo_timeout).await`. Its absolute timeout
does not reset on partial echo data. A timeout freezes the echo decision;
later data can still be collected without stripping a late matching line.
No automatic retransmission, blank probe or second command occurs in this
phase. An extended-data event is rejected rather than merged into the PTY.

The normalized output view removes only the verified first line plus its LF;
the original raw and normalized streams are unchanged. The final prompt stays
in the output. The line-oriented parser is not a full terminal emulator:
multi-line commands, physical hard-wrap reconstruction, literal tabs/control
characters and ambiguous first-line identity are outside this contract.
A non-echoing device can print the exact command as its first output line;
no stream-only algorithm can disambiguate that case. Use Disabled when the
device is known not to echo. Optional permits missing echo but is not a
guarantee against that ambiguity.

### Opt-in CLI echo diagnostic

```bash
cargo run --bin router-connect -- \
  --host 127.0.0.1 --username tester --fingerprint "$FINGERPRINT" \
  --key "$HOME/.ssh/YOUR_EXISTING_KEY" --verify-echo linux --command 'whoami'
```

Flags: `--verify-echo linux|network-cli|junos`, `--echo-policy required|optional|disabled`,
`--echo-timeout-ms 3000`, `--echo-with-prompt` (explicit rendered prefix).
The CLI uses the confirmed prompt discovery phase before the command, and
displays the normalized echo-filtered capture. Required rejection returns a
nonzero status, preserves already captured output, and disconnects without
resending anything. Command tail collection is still the idle-based diagnostic
(default 2000 ms) with a separate absolute command deadline; successful echo
verification does not validate the final prompt or command completion.
Use only against an already authenticated idle CLI where a blank probe
and the intended command are safe. The original CLI options are unchanged.

## Command Completion Engine (0.5.0)

`CommandSession` exclusively borrows one authenticated SSH PTY and discovers
its idle prompt before executing commands. Use it only with an authenticated
idle CLI safe for a blank-line probe. Each execution uses a fresh
`EchoCapture` and one asynchronous read loop, retaining the entire accepted
byte stream across the echo and completion phases. No command resend or
automatic probe occurs during command execution.

### Completion modes

| Mode | Completion condition (after echo policy is resolved) |
| --- | --- |
| Prompt | Immediate exact known prompt on active normalized line |
| Timing | At least one data event followed by a configurable quiet interval |
| Hybrid (default) | Exact known prompt AND a configurable quiet interval |

The timer is reset on every nonempty SSH data event, including control bytes.
Silence alone can end capture in the middle of a long command: this is
intentional Timing mode behavior. Hybrid is an AND operation, not a fallback
to Timing. The known prompt may also occur as command output; even a hybrid
match is a heuristic if that output remains quiet long enough.
No mode proves command execution success or infers shell exit status.

### Independent timing parameters

- Absolute command budget (default 30 s): starts before the write, never resets.
- Absolute echo budget (default 3 s): starts after the write, capped by the
  command deadline; partial echo does not reset it. Required echo rejection
  fails closed. Optional echo expiration preserves all later data.
- Timing silence interval (default 2 s): starts only after actual data, and
  resets on each data event. No bytes means no idle completion.
- Hybrid prompt quiet interval (default 300 ms): resets on each data event.
- Prompt discovery has its own budget and quiet interval, before the command.

### Rust API

```rust
use router_connect_rs::{CommandSession, CommandOptions, DiscoveryOptions,
    CompletionMode, SessionState, vendors::linux::LinuxPrompt};

let mut session = CommandSession::discover(
    &mut cli, &LinuxPrompt, DiscoveryOptions::default(),
).await?;
let result = session.execute("whoami", CommandOptions {
    mode: CompletionMode::Hybrid,
    ..Default::default()
}).await?;
assert!(result.completed());
println!("{}", result.output());
// Reuse this same SSH session without a fresh authentication or prompt probe.
if session.state() == SessionState::Ready {
    let second = session.execute("uname -a", CommandOptions::default()).await?;
    println!("{}", second.output());
}
```

`CommandResult` contains completion reason, echo status, elapsed duration,
prompt-match evidence, session state, error detail, accepted raw bytes,
normalized text (including echo and prompt), echo-filtered text, and derived
payload. Payload strips only the final active matched prompt when framing
completed, preserving its preceding newline and all historical prompt-like
output. Incomplete/failed framing preserves the echo-filtered partial capture.
The typed reasons are PromptMatched, Idle, PromptAndIdle, DeadlineExceeded,
EchoRejected, ChannelClosed, TransportError and CaptureError. Invalid options,
invalid command text and a non-ready session fail before sending any command.
Transport failures and capture limits return the available partial result.

Session states:

- Ready: initial discovery confirmed, or completion found both known prompt and
  a quiet interval (Hybrid or Timing with matching final prompt).
- NeedsResync: command started, cancelled, failed, ended on timing without
  known prompt, or ended on immediate prompt match without a quiet interval.
  Subsequent execution is rejected; no implicit recovery or resend.
- Closed: SSH channel closed during command.

Prompt mode deliberately does not authorize a second command because a
fragmented prompt may still have a delayed suffix, e.g. trailing whitespace.
Use Hybrid for normal multi-command reuse. Reconnect or explicitly establish
a known-safe CLI context after failure; rediscovery must never send a blank
probe to an active command or password dialogue. Nested jump login, privilege
mode changes, interactive pager handling and remote exit status were outside
the original engine. See the later explicit vendor, pager and mode APIs below.

### Opt-in CLI

```bash
cargo run --bin router-connect -- \
  --host 127.0.0.1 --username tester --fingerprint "$FINGERPRINT" \
  --key "$HOME/.ssh/YOUR_EXISTING_KEY" --execute linux --completion hybrid \
  --command 'whoami'
```

`--execute linux|network-cli|junos|eos|ios|frr|sonic|zebra-rs` selects the explicit vendor
profile (the additional drivers were introduced in v0.6.0).
`--completion prompt|timing|hybrid` defaults to hybrid.
`--timeout` is the overall command budget in seconds (also separately used
for SSH connection and discovery); `--idle-ms` controls Timing;
`--hybrid-quiet-ms` controls Hybrid; `--echo-timeout-ms`, `--echo-policy`
and `--echo-with-prompt` preserve the existing echo settings.
`--command-cr` uses CR for discovery and command termination.
The new mode is exclusive with the old diagnostics. Exit status indicates
the local framing result, not the remote command's exit code. The CLI
reports the reason and partial payload even on command framing errors.

## Vendor Drivers (0.6.0)

The generic `CommandSession` and `PromptProfile` remain available. A
`VendorDriver` provides the explicitly chosen prompt profile, a session-local
preparation plan and conservative CLI-error recognition for preparation.
`VendorSession` delegates execution to the existing command engine and
blocks application commands after unsuccessful preparation. It never infers
a device OS from its prompt, enters privilege/configuration mode, commits
configuration or writes startup files.

| Driver | CLI context | Paging preparation | Width preparation |
| --- | --- | --- | --- |
| linux | conventional shell | none | SSH PTY |
| eos | EOS EXEC | `terminal length 0` | SSH PTY |
| ios | IOS/IOS XE EXEC | `terminal length 0` | `terminal width N` |
| junos | operational CLI | `set cli screen-length 0` | `set cli screen-width N` |
| frr | vtysh | `no terminal paginate` | SSH PTY |
| sonic | SONiC Linux shell | none | SSH PTY |
| network-cli | generic EXEC prompt | unsupported | SSH PTY |
| zebra-rs (0.6.1) | native vty operational CLI | not verified; fail closed if requested | SSH PTY |

EOS preparation is restricted to EXEC mode because the same terminal length
setting in configuration mode may be persistent. Junos screen length zero
also turns off the session's restart-on-upgrade setting (see Juniper reference).
FRR is scoped to vtysh; a separately configured VTYSH_PAGER or version can
affect actual paging. Neither vtysh.conf nor environment variables are edited.
Linux and SONiC do not modify PS1, environment or shell startup files.

The IOS width range 40..511 and Junos range 40..1024 are conservative driver
policies. An unsupported width is rejected before the first preparation
command. The default CLI width is the requested SSH PTY column count (200 by
default). Preparation never changes the already negotiated PTY dimensions.

### Usage

```bash
cargo run --bin router-connect -- \
  --host 192.0.2.10 --username operator --fingerprint "$FINGERPRINT" \
  --key "$HOME/.ssh/YOUR_EXISTING_KEY" \
  --execute eos --prepare --completion hybrid --command 'show version'
```

Preparation is explicitly opt-in: omitting `--prepare` retains v0.5 behavior.
The existing diagnostic modes still accept the original profile names.
`--skip-paging` and `--skip-cli-width` independently omit preparation steps.
The generic `network-cli` grammar deliberately refuses preparation.

### Rust API

```rust
use router_connect_rs::{VendorSession, PreparationOptions, CommandOptions,
    DiscoveryOptions, vendors::eos::EosDriver};

let mut session = VendorSession::discover(
    &mut cli, &EosDriver, DiscoveryOptions::default(),
).await?;
let report = session.prepare(
    PreparationOptions::default(), CommandOptions::default(),
).await?;
assert!(report.accepted());
let result = session.execute("show version", CommandOptions::default()).await?;
println!("{}", result.output());
```

The plan is validated before any preparation command is sent. Every step
forces Required echo verification and Hybrid completion, even if the user's
normal command uses Timing/Optional. Each step inherits the absolute command
budget. The report retains individual CommandResults and recognized CLI
rejection lines. Preparation states: NotRequested, Prepared, Failed.
Outcomes: Prepared, CommandFailed, DeviceRejected.
Failure, invalid plan or cancellation is sticky; no next command/retry is
sent. Preparation is one-shot per VendorSession. A zero-step shell plan is
reported as Prepared with 0 steps, not as a change of remote settings.

Prepared means the steps were framed successfully with no recognized CLI
error, **not** that the actual remote settings were independently read back.
The error recognition is conservative and not exhaustive across OS releases.
Interactive pager response, privilege changes, login through a jump host,
automatic OS detection and Huawei-specific CLIs remain out of scope.
Real device verification is required; the embedded SSH fixtures are scripted
stateful models and do not implement full vendor operating systems.

### Vendor documentation

- Arista EOS CLI: https://www.arista.com/en/um-eos/eos-command-line-interface-cli
- Cisco IOS terminal length and width: https://www.cisco.com/c/en/us/td/docs/ios/fundamentals/command/reference/cf_book/cf_s5.html
- Junos screen length: https://www.juniper.net/documentation/us/en/software/junos/cli-reference/topics/ref/command/set-cli-screen-length-junos-cli.html
- Junos screen width: https://www.juniper.net/documentation/us/en/software/junos/cli-reference/topics/ref/command/set-cli-screen-width-junos-cli.html
- FRR vtysh pager: https://docs.frrouting.org/en/stable-7.4/vtysh.html

## Native Zebra-RS driver (0.6.1)

Select `--execute zebra-rs` for the native interactive `vty` CLI, not the
noninteractive `vtyctl vtysh` compatibility command.

- `hostname>` is operational; `hostname#` is configuration mode. The grammar
  accepts only the observed single-host identifier form. Prompt discovery still
  confirms the full prompt and command completion still matches it exactly.
- The driver does not infer a mode transition during a command. Automatic
  prompt renegotiation and mode management remain a v0.7.0 milestone.
- Width is negotiated through SSH PTY dimensions. No verified pager-disable
  command is available in this lab version. Default `--prepare` deliberately
  fails closed rather than pretending paging is disabled. Omit preparation
  or explicitly use `--prepare --skip-paging` for a zero-step operational
  preparation; this leaves pagination unchanged.
- The driver recognizes the observed `% No such command:` and
  `less: command not found` lines. `VendorSession::command_error(&result)`
  checks only completed results with a matched final prompt. A missing match
  does not prove command success.
- A recognized rejection is reported as `Device CLI error:` on stderr, while
  the payload, completion reason, session state and existing process exit
  convention remain unchanged. The exit status still describes framing,
  not device-command success.

```bash
rc_zebra --execute zebra-rs --completion hybrid --command 'show ip route'
rc_zebra --execute zebra-rs --completion hybrid --command 'show invalid-command'
```

See the [lab guide](docs/zebra-rs-lab.md) and [BDD instructions](tests/README.md)
for standalone offline testing and the optional real SSH test suite. The
opt-in pager continuation added in v0.6.2 is described below. Without opt-in,
a blocked pager still produces a bounded timeout.

## Pager Detection & Continuation (0.6.2)

```bash
rc_zebra --execute zebra-rs --completion hybrid --pager \
    --columns 80 --rows 5 --timeout 15 --command 'show ip route'
```

This opt-in path uses the observed Zebra-RS 26.12.4 native `vty` / less
protocol with the VT100 terminal. Vendor-specific recognition and response
bytes are in `vendors/zebra_rs.rs`; the engine owns timers, limits and
read/write sequencing. The original non-pager behavior is unchanged.

- Verify command echo, require Hybrid completion, and wait for a complete
  raw pager signature on the active normalized line followed by silence.
- Require the observed application cursor/keypad entry and the exact colon
  plus erase-line sequence, or reverse-video `(END)` plus erase-line sequence.
  A bare colon, incomplete sequence or marker after mode exit is not enough.
- Send one space byte for each new continuation marker, never a newline or
  retransmitted CLI command. If the last-page marker remains quiet, send one
  `q` byte. If the final router prompt arrives first, send nothing.
- Preserve the existing absolute command deadline. `--pager-max-advances`
  (default 32, range 1..1024) bounds space sends; exceeding it produces
  `PagerLimitExceeded` and NeedsResync. The single final quit is separate.
  `--pager-quiet-ms` defaults to 300 and must be shorter than the deadline.
- The raw stream remains intact. In the observed append-and-clear protocol,
  CR and erase-line clear each marker before the next page, so the existing
  terminal parser preserves all payload lines without arbitrary text stripping.
- The CLI reports `Pager advances:` and `Pager quits:`. A completed command
  still requires the learned final router prompt and its Hybrid quiet window.
  Limit/deadline/transport failures preserve partial output and prohibit reuse.

The library entry point is `VendorSession::execute_paged(command,
command_options, PagerOptions::default())`. Custom profiles can implement
`PagerProfile` for explicitly verified protocols. Only Zebra-RS has a profile
in this release; the CLI rejects unsupported vendors and non-vt100 terminal
types. Library calls must also use the verified terminal protocol.

This is not a general full-screen terminal emulator or pager automation for
other devices. The marker is a conservative heuristic, not cryptographic
proof: use it only in known idle CLI contexts with safe read-only commands.
Multi-row repaint, alternate-screen paging and native pager disable remain
unverified. Explicit native Zebra-RS mode transitions are provided by v0.7.0 below.

## CLI Mode Management & Prompt Renegotiation (0.7.0)

Ordinary commands still match only the previously confirmed full prompt.
Mode transitions are explicit operations on the same SSH PTY. No OS
auto-detection, privilege escalation, configuration commit, command resend
or blind rediscovery is performed.

The supported and observed native Zebra-RS plans are:

| From | To | Command | Expected full prompt |
| --- | --- | --- | --- |
| Operational | Configuration | `configure` | same hostname + `#` |
| Configuration | Operational | `exit` | same hostname + `>` |

The vendor driver constructs the exact target from the current confirmed
identity. A mode already active, unsupported vendor or invalid transition
is rejected before sending a command.

1. Require Hybrid completion and Required echo; allocate one absolute deadline
   for the transition command and independent confirmation.
2. Execute the transition exactly once, requiring the complete expected prompt
   and a quiet interval. Returning to the previous prompt yields
   `TransitionRejected`; an unrelated prompt cannot authorize a probe.
3. Keep the session NeedsResync, send one blank line only after the quiet
   expected target, and require the identical full prompt in a fresh capture.
4. Only then publish the new prompt/kind and mark the session Ready. A failed
   or cancelled transition retains the previous identity for diagnostics and
   forbids further commands. The command result and independent probe raw
   stream are retained separately in `ModeTransitionResult`.

### CLI

```bash
rc_zebra --execute zebra-rs --completion hybrid \
    --enter-config --exit-config --command 'show'
```

`--enter-config` explicitly requests entry before the application command.
`--exit-config` explicitly requests return afterwards, only if the application
command left a Ready session. It requires `--enter-config`. Both transitions,
and the command itself, use the same authenticated channel. Each operation has
its own configured timeout; the transition's first phase and confirmation share
that operation's budget. Do not combine this lab example with configuration
mutations. An interactive commit/discard/password dialogue must not be answered
automatically; it fails closed. Application command metadata is a snapshot
before the optional exit; transition metadata reports the final state.

### Rust API

```rust
use router_connect_rs::{CliMode, VendorSession, CommandOptions,
    DiscoveryOptions, vendors::zebra_rs::ZebraRsDriver};

let mut session = VendorSession::discover(
    &mut cli, &ZebraRsDriver, DiscoveryOptions::default(),
).await?;
let opts = CommandOptions::default();
let enter = session.transition_mode(CliMode::Configuration, opts).await?;
assert!(enter.confirmed());
let result = session.execute("show", opts).await?;
assert!(result.completed());
let exit = session.transition_mode(CliMode::Operational, opts).await?;
assert!(exit.confirmed());
```

`ModeTransitionResult::command` is the provisional command capture, not the
final transition outcome; check `confirmed()` before reuse. Confirmation is
still a heuristic based on the verified prompt, echo, quiet periods and a
fresh probe. The supplied vendor plan must describe an already known safe
mode-changing command. Only Zebra-RS is implemented in this release; other
vendors and nested/jump-host contexts require separate verified plans.

In the real lab the unprivileged vty requested `Root password:`. The
transition correctly failed closed. With the documented, isolated
[privileged CLI lab configuration](docs/zebra-rs-lab.md#privileged-lab-update-for-v070-mode-tests), both mode transitions were manually confirmed and
the five-row pager regression completed with two advances and one quit.
The interactive password dialog itself is not automated; it is a separate
requirement for future context and authentication management.


## Jump Host & Session Context Management (0.8.0)

This milestone adds **interactive PTY context switching** to VendorSession.
It is not a second connection created by russh and not OpenSSH ProxyJump
(direct-tcpip). A trusted caller explicitly selects the command, full target
prompt, target driver and return command. The target prompt is framing evidence
only, never proof of SSH authentication or device identity.

```mermaid
flowchart TD
    A["Outer SSH / Linux context (depth 1)"] -->|"trusted jump command"| B["Target echo + exact prompt + quiet"]
    B --> C["Independent blank probe"]
    C -->|"same target confirmed"| D["Push parent; activate target driver (depth 2)"]
    D --> E["Execute target commands"]
    E -->|"explicit return command"| F["Exact parent prompt + quiet + independent probe"]
    F -->|"confirmed"| G["Pop context; restore Linux driver (depth 1)"]
    B -->|"failure"| H["NeedsResync / Closed"]
    C -->|"failure"| H
    F -->|"failure"| H
```

- A root-inclusive stack depth limit of 8 prevents unbounded nesting. The
  library supports multiple levels; the diagnostic CLI supports one round trip.
- Every enter and return uses the existing Hybrid / required-echo transition
  engine with one absolute deadline including the independent confirmation.
- Distinct full prompt texts are required throughout the stack. Do not use
  ambiguous prompts (e.g. two devices both named router).
- Push/pop only after confirmation; failed validation before I/O does not
  invalidate a ready session. Failed or cancelled I/O leaves the last confirmed
  logical stack intact but unusable until reconnection.
- Driver and its preparation state are saved and restored on return. A new
  context starts NotRequested. Returning assumes the suspended parent shell's
  settings were not changed elsewhere; no settings read-back is implied.
- Leave configuration mode before leaving a target entered in operational
  mode. Never send a return command at root or in NeedsResync / Closed.
- No passwords, host-key confirmations, MFA codes or other interactive
  answers are generated. Never embed credentials in commands. For nested SSH,
  use preauthorized key authentication, BatchMode=yes and
  StrictHostKeyChecking=yes with independently verified host keys on the jump
  host. Do not disable host verification. This library does not inspect or
  enforce caller-provided shell commands or verify nested SSH host keys itself.
- Target preparation/pager/mode options refer to the target driver in CLI
  jump mode. With --enter-config, --exit-config is required before return.
  CLI output includes a snapshot of the application command and separate
  context transition state/depth, including the final return.

### API

```rust
use router_connect_rs::{VendorSession, JumpPlan, CommandOptions,
    DiscoveryOptions, SessionState,
    vendors::{linux::LinuxDriver, zebra_rs::ZebraRsDriver}};

// cli: authenticated outer CliTransport.
// command: trusted noninteractive nested CLI command, with independently
// verified host keys and preauthorized login if using nested SSH.
let mut session = VendorSession::discover(
    &mut cli, &LinuxDriver, DiscoveryOptions::default()).await?;
let options = CommandOptions::default();
let plan = JumpPlan::new(command, &ZebraRsDriver, "zebra-lab>", "exit")?;
let enter = session.enter_context(plan, options).await?;
anyhow::ensure!(enter.confirmed(), "jump failed");
let result = session.execute("show ip route", options).await?;
anyhow::ensure!(result.completed() && session.state() == SessionState::Ready,
    "target command not safely framed");
let leave = session.leave_context(options).await?;
anyhow::ensure!(leave.confirmed(), "return failed");
assert_eq!(session.context_depth(), 1);
```

### CLI (schematic; configure the jump host first)

```bash
router-connect --host JUMP_HOST --username tester \
    --fingerprint "$JUMP_FINGERPRINT" --key "$OUTER_KEY" \
    --execute linux --completion hybrid \
    --jump-command 'ssh -tt -o BatchMode=yes -o StrictHostKeyChecking=yes tester@TARGET' \
    --jump-vendor zebra-rs --jump-prompt 'zebra-lab>' \
    --jump-return-command exit --command 'show ip route'
```

The example requires trusted nested host-key configuration and a dedicated
authorized key on the jump host. The outer key is not forwarded or copied
by router-connect-rs. Use an independently verified target key, and ensure the
outer shell displays a distinct prompt and echoes the jump command. The
embedded fixture scripts the nested interaction; only the outer transport is
real SSH. The real nested SSH round trip was manually validated on the lab VM;
see the [reproducible jump-host lab](docs/zebra-rs-lab.md#v080-real-jump-host).

### Regression

```bash
cargo check --all-targets
cargo test --test mock_transport
cargo test --test cucumber -- --tags @jump
cargo test
```

Six new offline BDD scenarios (RC-100–105) cover round trip, unanswered
password/host-key challenges, wrong target, wrong return and unstable target
during confirmation. Rust tests cover multi-level LIFO restoration, context
preparation isolation, root and ambiguous-prompt refusal, mode safety,
failed return, cancellation and plan validation. The v0.8.0 offline suite
and five direct live Zebra-RS scenarios passed on the Ubuntu ARM64 VM
(5 live scenarios, 53 steps).

Manual real jump-host validation on 2026-12-30:

| Phase | Confirmed prompt | Context depth | Active driver | Result |
| --- | --- | --- | --- | --- |
| Outer SSH | `tester@bngblaster:~$` | 1 | Linux | Discovered |
| Nested SSH | `zebra-lab>` | 2 | Zebra-RS | Confirmed / Ready |
| `show ip route` | `zebra-lab>` | 2 | Zebra-RS | PromptAndIdle / Echo Verified / Ready; 345 ms |
| Return | `tester@bngblaster:~$` | 1 | Linux | Confirmed / Ready |

The complete routing table was returned without command echo or prompt.
345 ms is the application command duration, not total round-trip duration.
The new opt-in automated scenario RC-106 lives in `tests/features_jump` and
passed on the lab VM (1 scenario, 11 steps) before the v0.8.0 tag. See [test commands](tests/README.md#real-jump-host-rc-106-opt-in).
The nested SSH host key was verified with the dedicated OpenSSH config;
router-connect-rs pins the outer SSH host fingerprint independently.

## Concurrent Device Sessions (0.9.0)

```mermaid
flowchart TD
    A["Application: Vec of SessionJob"] --> B["SessionManager bounded concurrency"]
    B --> C["Linux / fresh SSH and PTY"]
    B --> D["Zebra-RS / fresh SSH and PTY"]
    B --> E["Linux to Zebra-RS jump / fresh SSH and PTY"]
    C --> F["SessionReport in input order"]
    D --> F
    E --> F
```

The manager orchestrates independent async device jobs with a configurable
limit per batch. It does not pipeline commands in a PTY, cache connections,
or share transport/driver/session state. Each job opens its own authenticated
SSH connection and uses the existing VendorSession command engine.
The limit includes connection setup and the bounded disconnect attempt.

### API and semantics

- `SessionManager::new(max_concurrent)` rejects zero. Multiple invocations
  have separate limits; callers requiring a shared global limit should submit
  one batch or coordinate invocations themselves.
- `SessionJob::new(id, config, auth, plan)` takes owned connection and auth
  settings. IDs must be unique and nonempty within the batch; duplicate IDs
  fail before network I/O. Invalid individual plans return a validation
  failure without affecting other jobs.
- `SessionPlan` accepts a sequential list of trusted commands and explicit
  vendor driver, with optional preparation, one jump round trip and pager.
  All application commands require Hybrid completion and verified echo.
  Existing mode transitions and multiple nested context control remain
  available in the lower-level VendorSession API, not as batch plan stages.
- `run(jobs, &cancellation)` returns exactly one structured SessionReport
  per job, in original input order. Reports retain completed command
  results (including raw/normalized output and framing state), known CLI
  rejection, enter/return and preparation results when returned by the
  engine, last confirmed identity and cleanup diagnostics. No credentials
  or connection settings are copied to reports.
- Separate command/connect/discovery budgets remain in force. The
  additional session timeout (default 60 s) begins upon admission, not
  submission, and includes all work before disconnect. Cleanup has a
  separate two-second maximum. Elapsed time is measured starting at
  admission and includes cleanup, not queue waiting.
- A framing failure or known device rejection stops subsequent commands in
  that job. A rejected or failed nested job is disconnected rather than
  automatically issuing a return or recovery command. Unknown device errors
  or exit status cannot be inferred merely from successful framing.
- A cancellation handle clones the same one-shot signal. Call `cancel()`
  to stop queued and active work; await the batch to receive reports and
  allow the bounded disconnect attempts. Pending jobs do not connect.
  Successfully completed command records remain; a command interrupted
  mid-operation by total deadline or cancellation has no returned capture.
  A completed engine-level deadline result does retain partial output.
  Interrupted connected work is conservatively marked NeedsResync.
- Caller-driven cancellation does not guarantee that a remote command stops
  executing or roll back changes. Connecting futures may be dropped before a
  transport is available for explicit disconnect, and a running blocking
  key-load operation cannot necessarily be interrupted. Dropping the entire
  batch future cannot await async cleanup; prefer cooperative cancellation.
  Returned operation errors are isolated; a panic in user-supplied driver
  code is not caught. There are no detached manager-owned worker tasks.
- `succeeded()` means all planned operations completed, with no known
  vendor rejection or reported disconnect error. Last state is a snapshot
  before disconnect, not a reusable session. Outputs and command text may
  be sensitive; reports deliberately do not implement Debug or Display.

```rust
use router_connect_rs::{BatchCancellation, SessionJob, SessionManager, SessionPlan,
    vendors::linux::LinuxDriver};

// Each job has its own ConnectConfig and AuthMethod, supplied by the caller.
let plan = SessionPlan::new(&LinuxDriver, vec!["whoami".into(), "uname -s".into()]);
let job = SessionJob::new("linux-01", connect_config, auth_method, plan);
let cancellation = BatchCancellation::new();
let manager = SessionManager::new(5)?;
let reports = manager.run(vec![job], &cancellation).await?;
for report in &reports {
    println!("{}: {:?}", report.id, report.outcome);
}
```

The caller can move a clone of the cancellation handle into its own control
task and call `cancel()` while the batch is running. It should still await
the manager result. The sample below does not install a Ctrl-C handler.

### Local real-device example

The existing Linux and Zebra-RS lab accounts and persistent jump-key setup
must already work. This example uses three independent jobs: Linux commands,
direct Zebra-RS routing table, and the same routing table via the Linux jump
host. Use only the disposable loopback lab. Each job has its own connection.
Set the verified fingerprints from their trusted local consoles (do not
trust an unverified network scan):

```bash
export RC_LAB_KEY="$HOME/.ssh/bdd_lab_ed25519"
export RC_LAB_LINUX_FP="$(ssh-keygen -lf     /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')"
export RC_LAB_ZEBRA_FP="$(sudo docker exec zebra-ssh-lab     ssh-keygen -lf /etc/ssh/hostkeys/ssh_host_ed25519_key.pub | awk '{print $2}')"

cargo run --example concurrent_lab -- 2
```

Argument 2 means at most two concurrent sessions. The example prints escaped
payloads and structured outcome summaries in input order and exits nonzero
if any report failed. It does not modify router configuration.

### Regression

```bash
unset RC_BDD_JUMP RC_BDD_ZEBRA_RS RC_BDD_LIVE
cargo check --all-targets
cargo test --test concurrent_sessions
cargo test --test cucumber -- --tags @concurrent
cargo test
```

Seven offline BDD scenarios RC-110–116 share actual embedded-SSH contract
tests with the integration test target. Two concurrent no-prompt commands
are observed at independent mock servers before cancellation; a third
queued server must not accept a connection. Other tests cover input/command
ordering, isolated host-key/command/device errors, session deadline,
queue-time budget, jump plus pager, and invalid or pre-cancelled jobs.
The v0.8.0 release passed 69 offline BDD scenarios, five direct live
Zebra-RS scenarios (53 steps) and RC-106 (11 steps), and was pushed and tagged.
The user reported the complete v0.9.0 regression green. The live example
also completed all three jobs with concurrency limits 1, 2 and 3
(9 session reports and 12 commands total). The measured per-job elapsed
times in ms were:

| Job | Limit 1 | Limit 2 | Limit 3 |
| --- | ---: | ---: | ---: |
| Linux | 1450 | 1452 | 1575 |
| Zebra direct | 1141 | 1074 | 1069 |
| Zebra via jump | 2611 | 2628 | 2730 |

The estimated batch durations from those job durations are 5202, 3702,
and 2730 ms respectively. They are estimates, not measured wall-clock
batch timings.


## Persistent Session Management (0.10.0)

Validated on Ubuntu ARM64: 82 offline Cucumber scenarios and all six persistent
integration tests passed. The live example reused Linux, direct Zebra-RS and
nested Zebra-RS sessions for two rounds. The jump context remained at depth 2
in both rounds, then returned to Linux at depth 1; all three sessions closed OK.


SessionRegistry complements (does not replace) SessionManager. One named
entry owns a fresh authenticated SSH transport and a VendorSession. The
internal engine supports owned or borrowed transports; the existing
borrowed API is retained. No self-referential pointers, implicit
credential cache or automatic reconnect are needed.

```mermaid
flowchart TD
    A["Application"] --> B["SessionRegistry"]
    B --> C["ID linux / async mutex"]
    B --> D["ID zebra / async mutex"]
    C --> E["Owned SSH / sequential commands"]
    D --> F["Owned SSH / sequential commands"]
    E --> G["Existing Command Engine"]
    F --> G
```

- Explicit `open(id, config, auth, driver, discovery)` stores a session only
  once authenticated and prompt discovery succeeds. Drivers must have a
  static lifetime (built-in drivers already do). Duplicate IDs and capacity
  violations are rejected before SSH I/O.
- `execute`, `health_check`, `prepare`, `enter_context`, `leave_context`,
  and `transition_mode` borrow the registry and lock exactly one named
  session. Requests on independent IDs can overlap, requests on the same
  PTY serialize. Open/close/reconnect/reap/shutdown require exclusive
  registry access; open is sequential in this API.
- A passive quiet window (default 100 ms) precedes every stored-session
  operation. Any received bytes, extended data or channel close invalidate
  reuse; do not silently drain unsolicited output and send new commands.
  Silence alone is not proof of liveness and does not eliminate the race
  with output arriving after the check. A health check is an explicit
  caller-selected read-only CLI command using verified echo and Hybrid.
- Failed framing or cancellation during I/O blocks reuse. Fully framed,
  recognized CLI rejections remain separate from framing and may leave
  Ready; caller decides whether to proceed. No command resend or retry.
- A snapshot reports last confirmed vendor, prompt, context depth and
  state, not independent evidence of remote liveness. Nested contexts and
  preparation state survive across calls. No automatic leaving of modes
  or nested contexts.
- Default capacity 8, idle interval 300 seconds, bounded disconnect
  2 seconds. Idle expiry rejects new operations; `reap_idle()` must be
  called explicitly by the application to disconnect expired entries and
  release slots. No background cleanup loop, automatic eviction or load
  balancing. The idle clock starts at last operation completion; a
  cancelled operation may retain the prior start timestamp.
- `reconnect` explicitly removes the named entry and opens a caller-provided
  replacement using new supplied connection/auth parameters; failure
  leaves the ID absent. `close` and `shutdown` remove entries and attempt
  bounded disconnect without sending CLI exit/commit/discard. The
  application must restore/resolve configuration context before closing
  when appropriate. Dropping futures cannot guarantee remote command
  cancellation or awaited disconnect; explicitly await cleanup.

### API

```rust
use router_connect_rs::{SessionRegistry, RegistryOptions, DiscoveryOptions,
    CommandOptions, vendors::linux::LinuxDriver};

let mut registry = SessionRegistry::new(RegistryOptions::default())?;
registry.open("linux", config, auth, &LinuxDriver, DiscoveryOptions::default()).await?;
let first = registry.execute("linux", "whoami", CommandOptions::default(), None).await?;
let second = registry.execute("linux", "uname -s", CommandOptions::default(), None).await?;
assert!(first.result.completed() && second.result.completed());
registry.close("linux").await?;
```

### Live lab example

Reuse the existing three RC_LAB_KEY, RC_LAB_LINUX_FP and RC_LAB_ZEBRA_FP
environment variables from the concurrent example. Run:

```bash
cargo run --example persistent_lab
```

Opens three sessions, keeps the jump target active across two rounds of
concurrent read-only commands, explicitly returns to Linux, runs a health
check, and disconnects all registry entries. No extra container is needed.
The lab and regression tests must be run on the VM before this release.

### Offline regression

```bash
unset RC_BDD_JUMP RC_BDD_ZEBRA_RS RC_BDD_LIVE
cargo check --all-targets
cargo test --test persistent_sessions
cargo test --test cucumber -- --tags @persistent
cargo test
```

Six scenarios RC-120–125 cover same-session serialization and distinct
session overlap, idle/capacity rules, timeout/reconnect, unsolicited data,
persistent nested and mode contexts, pager and framed rejection.
The six native persistent-session tests and the matching Cucumber scenarios passed in the v0.10.0 lab qualification.

### Completed development milestones leading to 1.0

- 0.10.0: persistent named sessions and controlled reuse
- 0.11.0: explicit in-band interactive authentication and dialog handling
- 0.12.0: API stabilization, integration regression and release hardening
- 1.0.0: initial stable public API, with final qualification required

Additional vendors, native ProxyJump and Python bindings are follow-up
features, not prerequisites for this core release.


## Explicit interactive dialogs (0.11.0)

Validated on Ubuntu ARM64: 93 offline Cucumber scenarios (518 steps), all 11
interactive dialog integration tests and the live Bash example passed.
Both replies were sent, the command echo and final prompt were verified,
the sensitive transcript was suppressed, and a follow-up whoami returned
tester on the same connection.


A dialog is an opt-in ordered list of exact active terminal lines and single-line
replies. This is in-band PTY interaction, not the SSH keyboard-interactive
authentication protocol. The outer SSH connection still uses pinned host keys
and password or public-key authentication.

```rust
use router_connect_rs::{CommandOptions, DialogPlan, DialogStep};
use std::time::Duration;
// registry is an existing SessionRegistry with a confirmed "linux" session.
let plan = DialogPlan::new(vec![
    DialogStep::reply("Confirm? ", "yes")?,
    DialogStep::secret("Password: ", rpassword::prompt_password("Password: ")? )?,
], Duration::from_millis(300))?;
let report = registry.execute_dialog("linux", "trusted-interactive-command",
    CommandOptions::default(), &plan).await?;
assert!(report.completed());
assert!(report.output.is_none());
```

- Exact active-line matches (including trailing spaces), no substring/regex
  password guessing. Require a verified initial command echo, complete parser
  state, fresh bytes, and quiet time before sending each reply.
- At most 16 unique ordered markers, one response per step, one absolute
  command deadline. Missing/repeated/out-of-order known steps fail closed;
  unknown questions receive no input and eventually time out.
- Public-only plans return normalized output (including dialog text).
  Plans containing any secret suppress the entire result transcript and error
  strings, even if a target echoes the secret back. The in-memory parser and
  SSH buffers are not zeroized; do not enable dependency-level wire logging.
  A remote endpoint may independently log or later emit secrets; this is not
  a credential vault or a guarantee against a malicious remote.
- Dialogs cannot run together with automatic paging in this release. They
  require Hybrid completion and required echo. Cancellation after a command
  starts leaves the session invalidated. No automatic replay.
- VendorSession and SessionRegistry also expose enter_context_dialog with a
  caller-provided JumpPlan. Like ordinary context transitions, the target
  prompt is independently confirmed before the context stack changes.
  The nested SSH client must already have strict host-key verification
  configured. Do not send blanket "yes" to unknown host-key questions.
- CommandResult completion is framing, not semantic authentication success;
  caller-defined verification remains necessary. An interactive jump requires
  a distinct exact target prompt and confirmation.
- Dialog rules deliberately live outside universal vendor behavior. A caller
  or vendor adapter can define known prompts for a specific operation; no
  automatic default password answers or confirmation policy.
- Library API only for now. No secret-bearing CLI flags, no native SSH
  keyboard-interactive/MFA support, no implicit login or privilege escalation.

Run the shared fixture tests and the read-only local Bash demonstration:

    cargo test --test interactive_dialogs -- --nocapture
    cargo test --test cucumber -- --tags @dialog
    cargo run --example dialog_lab

The live example uses a fake token, not an actual credential, and verifies a
subsequent whoami on the same connection. It needs RC_LAB_KEY and the verified
RC_LAB_LINUX_FP already used for concurrent and persistent examples.


## Release hardening (0.12.0)

Version 0.12.0 introduced centralized connection validation, canonical
OpenSSH SHA256 fingerprint checks, checked deadlines, a bounded SSH startup
queue, and fail-closed regression scenarios. Prompt identities are canonical
when built directly or learned by discovery. Invalid reconnect settings are
rejected before removing the original session.

For automation expecting a nonzero CLI exit status on a known device-level
error, opt in with `--execute <vendor> --strict-device-errors`. Default CLI
behavior remains compatible with earlier diagnostic and BDD contracts.
Sensitive dialog capture suppression, explicit lifecycle management and
vendor-specific behavior remain unchanged.

- [Public API and security contract](docs/api-contract.md)
- [Release checklist](docs/release-checklist.md)

Refresh the tracked lockfile for the new version, then run the offline gate:

    cargo check --all-targets
    bash scripts/release-check.sh

This checks locked dependencies, all targets, native/embedded SSH/BDD tests,
doc examples, API documentation, and the optimized CLI build. The gate
disables live BDD and transcript attachments, and writes to a new report
directory (or an explicitly selected empty RC_BDD_ALLURE_DIR). Test metadata
and command diagnostics may still contain information; inspect before sharing.

GitHub Actions runs the same gate on main, feature branches, tags and pull
requests on Ubuntu x86_64. The local ARM64 live lab remains a separate release
requirement. This is CI configuration, not a claim that the hosted run has
already succeeded. Publication to crates.io is a manual maintainer step.
No automatic publication or deployment is configured.

## License

This project is licensed under the [MIT License](LICENSE).
The v1.0.1 release adds explicit license metadata and the version update;
no SSH behavior, public API, or dependency version changes are included.
