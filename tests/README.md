# Router-connect BDD

Only this repository is under test; the executable is the one Cargo builds from
the current source, not a separately installed binary. No external framework
repository or production dependencies are required. The approach is inspired
by slieberth/rust-network-bdd (Gherkin, Cucumber, Allure).

## Offline / CI (default)
```bash
cargo test --test cucumber
cargo test --test cucumber -- --tags @cli
```
Only self-contained scenarios (offline CLI and embedded SSH) are discovered by default. These also run with ordinary
`cargo test`. The test dependencies are dev-dependencies.

## Local integration lab (explicit opt-in)
Live scenarios are restricted to 127.0.0.1, user tester, and short read-only lab
commands. Configure the key and an independently trusted host fingerprint.
```bash
export RC_BDD_KEY="$HOME/.ssh/bdd_lab_ed25519"
export RC_BDD_FINGERPRINT="$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')"
export RC_BDD_PROMPT='tester@bngblaster:~$'
RC_BDD_LIVE=1 cargo test --test cucumber
RC_BDD_LIVE=1 cargo test --test cucumber -- --tags @timing
```
This version uses an unencrypted lab key; encrypted-key and password tests
remain manual until test credential provisioning is implemented. No password
or passphrase appears in test files or commands. Do not copy private keys into
the repository. Every command uses a new SSH session. No prompt-aware engine
is assumed: the 2-second idle case intentionally verifies incomplete capture.
The legacy live-test helper interprets the diagnostic escape format only for
these assertions; the production Terminal Parser is available since v0.2.0.

## Allure reports
Each scenario writes a unique Allure result JSON and, where available, a
CLI transcript. Exit code, scenario and executed-step status and timing are
recorded. Login banners/MOTD are omitted; reports remain local and ignored
by Git. Review attachments before sharing. Allure results accumulate across
runs, so use a separate run directory/archive old results if comparison is
needed. For a fresh run, move the current results directory aside:
```bash
if [ -d allure-results ]; then mv allure-results "allure-results.old.$(date +%s%N)"; fi
cargo test --test cucumber
npx --yes allure@3 generate allure-results
npx --yes allure@3 open allure-report --port 8088
```
The report CLI is optional; the Rust BDD runner does not require Node. Node and
Allure CLI are needed only to render the interactive HTML report.

## Embedded mock SSH fixture (0.1.2)

```bash
cargo test --test mock_transport
cargo test --test cucumber -- --tags @mock
```

The embedded fixture runs on a dynamic loopback TCP port and uses a fresh host
key, authorized client key and random test password. The temporary client key
is automatically removed. No real shell is launched. The mock command
dictionary sends predefined chunks with configurable relative delays; actual
SSH packet boundaries may differ from writes. The default BDD run now covers
offline CLI and embedded SSH scenarios without external credentials. The live
OpenSSH scenarios remain opt-in for independent interoperability coverage.
The fixture is intentionally single-session and single-in-flight-command;
additional vendor profiles and interactive state machines are future work.

## Terminal Parser (0.2.0)

```bash
cargo test --test terminal_parser
cargo test --test cucumber -- --tags @terminal
cargo test --test mock_transport
cargo test
```

The same deterministic byte fixtures are shared by native regression tests
and Cucumber scenarios. Every fixture is tested at every possible two-chunk
split and byte-by-byte. Native tests also cover incremental views, resource
limits, unsupported commands and malformed/incomplete input. The mock
transport integration test passes real SSH read chunks to the parser.
No real router, external account or new runtime dependency is needed.

## Prompt Discovery & Detection (0.3.0)

```bash
cargo test --test prompt_detection
cargo test --test mock_transport -- --nocapture
cargo test --test cucumber -- --tags @prompt
cargo test
```

Native grammar and exact detection tests cover Linux, a shared EOS/FRR/IOS-like
grammar, Junos, extension via an explicit custom profile, arbitrary SSH chunk
boundaries, pending terminal sequences and false positives.
The embedded SSH fixture now responds to a blank newline with fragmented prompt
output and supports three scripted transitions (`jump mock-router`,
`jump unstable`, `exit`) on its single SSH channel. No real shell is launched.
BDD exercises valid confirmation, transition and return, changed confirmation
and deadline without a matching profile. Existing raw CLI and terminal fixtures
remain in the suite.

## Echo Verification & Removal (0.4.0)

```bash
cargo test --test echo_verification
cargo test --test mock_transport -- --nocapture
cargo test --test cucumber -- --tags @echo
cargo test
```

Native tests cover every two-chunk split of an echo and its output, incomplete
echo, repeated payload, exact whitespace/prefix, optional/disabled policy,
UTF-8/control normalization and parser limits. Real SSH fixture tests cover
fragmented/coalesced writes, optional missing echo, late data after an absolute
echo timeout, and the explicitly learned prompt prefix. Seven Cucumber
scenarios exercise the public CLI and inspect the normalized stream directly
without the older test-helper echo stripping. The scripted mock still launches
no real shell; the fixture-specific stopping conditions in native tests do not
implement production command completion.

## Command Completion Engine (0.5.0)

```bash
cargo test --test command_options
cargo test --test mock_transport -- --nocapture
cargo test --test cucumber -- --tags @command
cargo test
```

Options tests cover defaults and validation before any send. SSH integration
tests verify all three modes; delayed and continuous output; a transient
exact prompt; echo timeout; missing prompt; no received bytes; cancellation;
and two sequential commands over one authenticated session. Nine Cucumber
scenarios exercise CLI result metadata, partial output, exact payload line
counts, timeout rejection and conservative session readiness.
The existing diagnostics and all previous suites remain part of regression.

## Vendor Drivers (0.6.0)

```bash
cargo test --test vendor_drivers
cargo test --test mock_transport -- --nocapture
cargo test --test cucumber -- --tags @vendor
cargo test
```

Unit tests check the separate preparation plans, mode/width guards, error
patterns and prompt grammar. Stateful vendor SSH integration fixtures record
commands and track paging/width settings; tests cover ordering, one-shot
preparation, blocked commands after rejection or timeout, validation before
sending setup commands and shell no-op drivers. Ten Cucumber scenarios
exercise actual CLI arguments and check both reported preparation and
fixture state / commands sent. These mocks are not real NOS interoperability
tests; verify against EOS/IOS/Junos/FRR/SONiC targets separately.

## Zebra-RS real-device interoperability lab (manual, v0.6.0)

The native Zebra-RS 26.12.4 CLI has been tested over real OpenSSH against the
`network-cli` profile, independently of the embedded mock fixtures. See the
[lab guide](../docs/zebra-rs-lab.md) for image creation, authentication, commands
and observed results. The lab uses a loopback-only published SSH port 2222.

This is manual integration evidence, not an additional passing Cucumber
feature. This historical v0.6.0 validation is supplemented by the v0.6.1 scenarios
below. The default `cargo test` suite remains independent of this container.
Automatic pagination and prompt mode transitions are deliberately not asserted
as supported yet.

## Zebra-RS driver and opt-in lab BDD (0.6.1)

Offline (includes the scripted Zebra-RS SSH fixture; no Docker required):

```bash
cargo test --test vendor_drivers
cargo test --test cucumber -- --tags @zebra_rs
cargo test
```

Four offline scenarios cover complete routing output, native CLI error
recognition, pager timeout and refusal of unverified preparation. The
fixture models the observed CLI, not a fully functional pager or routing stack.
The native SSH integration test additionally executes a successful show command
after a device rejection on the same connection.

Live-only (three scenarios against the existing Zebra-RS SSH lab):

```bash
export RC_BDD_ZEBRA_KEY="$HOME/.ssh/bdd_lab_ed25519"
export RC_BDD_ZEBRA_FINGERPRINT="$(sudo docker exec zebra-ssh-lab \
    ssh-keygen -lf /etc/ssh/hostkeys/ssh_host_ed25519_key.pub | awk '{print $2}')"
RC_BDD_ZEBRA_RS=1 cargo test --test cucumber -- --tags @zebra_rs
```

The runner selects a separate feature directory, `tests/features_zebra_rs`.
It connects only to `127.0.0.1:2222` as `tester` with the explicit key and
trusted fingerprint. Do not combine `RC_BDD_ZEBRA_RS=1` with `RC_BDD_LIVE=1`
(the latter selects the legacy Linux lab). Each scenario opens a fresh
SSH connection and executes only the two approved read-only show commands.
The 5-row test expects the unmodified pager-enabled lab from v0.6.0 and
deliberately times out. Do not enable a pager bypass for this baseline suite.

## Pager detection and continuation (0.6.2)

Offline regression:

```bash
cargo test --test pager
cargo test --test mock_transport
cargo test --test cucumber -- --tags @pager
cargo test
```

Raw fixture tests feed the observed VT100 markers at every possible two-chunk
split and byte-by-byte. Native SSH tests check concatenated output, exact
space/quit bytes, session reuse, advance limit, absolute deadline, ordinary
colon output and a transient END marker. Five new BDD scenarios cover no-op,
multi-page transport, the page limit, ordinary colon and transient END.

Live lab (same key/fingerprint variables as v0.6.1):

```bash
RC_BDD_ZEBRA_RS=1 cargo test --test cucumber -- --tags @pager
RC_BDD_ZEBRA_RS=1 cargo test --test cucumber -- --tags @zebra_rs
```

One additional live scenario verifies the whole routing table at five PTY
rows. The original timeout scenario still runs without `--pager` and is
expected to fail framing safely. Keep the pager-enabled lab configuration.

## Mode transitions and prompt renegotiation (0.7.0)

```bash
cargo test --test mode_management
cargo test --test mock_transport
cargo test --test cucumber -- --tags @mode
cargo test
```

Unit tests check the Zebra-RS transition plans and required echo/Hybrid
policies. Native SSH tests check two independently confirmed changes on the
same connection, same-mode refusal, exact command ordering, old-prompt
rejection, unexpected hostname and failed confirmation, and ordinary execute
not adopting a changed prompt. Four offline BDD scenarios cover the cycle
and failure paths.

The real-device scenario uses only `configure`, read-only `show`, and
`exit`, with exactly one authenticated connection and a fresh blank-line
probe after each mode change. Run the existing Zebra-RS lab using its
documented fingerprint/key variables:

```bash
RC_BDD_ZEBRA_RS=1 cargo test --test cucumber -- --tags @mode
RC_BDD_ZEBRA_RS=1 cargo test --test cucumber -- --tags @zebra_rs
```

Use a clean lab without pending configuration edits. The v0.7.0 mode test
requires the documented [privileged lab update](../docs/zebra-rs-lab.md#privileged-lab-update-for-v070-mode-tests); an unprivileged vty asks for the
root password. These tests do not commit or discard configuration. The
default offline suite does not require the lab.

Manual v0.7.0 validation succeeded with both mode transitions Confirmed and
Session Ready, followed by a five-row pager regression (2 advances, 1 quit,
complete payload). Rerun the whole live suite before the release.


## Interactive jump contexts (0.8.0)

```bash
unset RC_BDD_ZEBRA_RS RC_BDD_LIVE RC_BDD_JUMP
cargo test --test mock_transport
cargo test --test cucumber -- --tags @jump
```

The Jump fixture uses one real loopback SSH transport with scripted CLI
context changes. It never runs a nested OS shell, real nested SSH process or
credential/host-key challenge handler. Six BDD scenarios exercise the actual
CLI and check exact mock input order, including independent empty probes.
Rust tests also exercise multiple nested contexts and state restoration,
precondition failures and cancellation. The existing five live Zebra-RS
tests remain separate; RC-106 provides the opt-in live nested SSH test below.

### Real jump host (RC-106, opt-in)

The manual round trip on the Ubuntu ARM64 VM succeeded on 2026-12-30:
outer Linux prompt, confirmed Zebra-RS prompt/depth 2, complete route table,
verified echo, confirmed Linux return/depth 1 and Ready. The application
command took 345 ms; that excludes jump and return. The five direct Zebra-RS
live BDD scenarios also passed (53 steps) with the v0.8.0 engine.

Set up the two authorized keys and nested SSH config in the
[real jump-host lab guide](../docs/zebra-rs-lab.md#v080-real-jump-host).
Run RC-106 separately:

```bash
unset RC_BDD_LIVE RC_BDD_ZEBRA_RS
export RC_BDD_JUMP_KEY="$HOME/.ssh/bdd_lab_ed25519"
export RC_BDD_JUMP_FINGERPRINT="$(ssh-keygen -lf \
    /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')"
RC_BDD_JUMP=1 cargo test --test cucumber -- --tags @jump_live
```

The fingerprint here is the **outer Linux host**, not the Zebra-RS container.
The nested OpenSSH client's dedicated config on the jump host verifies its
own target key. The test only uses the fixed loopback lab, fixed read-only
show command, and explicit return. It checks ordered entry and return
confirmations, depths, drivers, prompt identities, one outer SSH login
marker, completed framing and clean routing payload. The parent prompt
defaults to `tester@bngblaster:~$`; set RC_BDD_PROMPT if deliberately using
another canonical Linux prompt. RC-106 is separate from the five direct
Zebra-RS tests and the default offline tests. Do not select multiple live
lab modes at once. The automated scenario passed on the lab VM (11 steps) before tagging v0.8.0.

## Concurrent sessions (0.9.0)

```bash
unset RC_BDD_JUMP RC_BDD_ZEBRA_RS RC_BDD_LIVE
cargo check --all-targets
cargo test --test concurrent_sessions -- --nocapture
cargo test --test cucumber -- --tags @concurrent
cargo test
```

The Rust integration suite and seven new Cucumber scenarios share the
contract helpers in `tests/support/concurrency.rs`. Each device fixture
binds a different ephemeral loopback port with independently generated
SSH keys; no external lab or Docker is required.

| Scenario | Contract |
| --- | --- |
| RC-110 | Input-order results and ordered commands on independent PTYs |
| RC-111 | Observe two live outstanding commands; queued third accepts no connection on cancellation |
| RC-112 | Host-key, framing and vendor rejection errors do not stop healthy jobs |
| RC-113 | Session deadline interrupts work and preserves completed results |
| RC-114 | Queue wait does not consume session budget |
| RC-115 | Independent jump and pager handling |
| RC-116 | Invalid plans, duplicate IDs and pre-cancel do not connect |

These use real outer SSH connections but scripted device responses, not
real nested OpenSSH or routing daemons. For the live parallel lab example
see [Concurrent Device Sessions](../README.md#local-real-device-example).
Retest the independent five Zebra-RS scenarios and RC-106 after the full
offline suite. No live batch test is run by default.


## Persistent sessions (0.10.0)

```bash
unset RC_BDD_JUMP RC_BDD_ZEBRA_RS RC_BDD_LIVE
cargo check --all-targets
cargo test --test persistent_sessions -- --nocapture
cargo test --test cucumber -- --tags @persistent
cargo test
```

Six BDD scenarios RC-120–125 share real loopback SSH contract helpers with
Rust integration tests: reuse and serialization, concurrency across IDs,
idle expiration/capacity, timeout/reconnect, unsolicited bytes, jump/mode
context preservation, pager and framed vendor rejection. The fixture
emulates nested CLI changes, not actual nested OpenSSH. For the live lab
use `cargo run --example persistent_lab` with the same environment variables
as the concurrent example. Run direct Zebra-RS and RC-106 regressions too.


## Interactive dialogs (0.11.0)

`cargo test --test interactive_dialogs -- --nocapture` and
`cargo test --test cucumber -- --tags @dialog` run the same embedded SSH
contracts (RC-130–140). Each owns a fresh ephemeral SSH connection. The mock
deliberately echoes a dummy secret to verify that sensitive results contain
no transcript. Wrong-order, missing, repeated and unknown challenges do not
authorize extra replies; failed sessions cannot be reused. No actual
credentials or external routers are required. The opt-in `dialog_lab` example
runs a harmless Bash read sequence on the Linux lab.


## Release hardening (0.12.0)

`cargo test --test release_contract -- --nocapture` and
`cargo test --test cucumber -- --tags @release` exercise RC-150–156.
The complete offline suite passed 100 scenarios and 539 steps on the v0.12.0 ARM64 qualification run. The same tests check
local configuration validation before I/O, deadline overflow, early shell
data, capture overflow, strict CLI error status, canonical prompt identity,
and validation before destructive reconnect. A transport unit test bounds
startup bytes and event count. Rustdoc checks the public construction API.

`bash scripts/release-check.sh` isolates the offline run. Set
`RC_BDD_ALLURE_DIR` to an empty directory for a separate report and
`RC_BDD_NO_TRANSCRIPTS=1` to omit CLI attachments from any BDD invocation.


## Initial stable release (1.0.0)

The version transition intentionally changes no command-engine or vendor-driver
behavior. Run the full locked release gate on the final commit and independently
rerun the opt-in Linux/Zebra-RS/jump-host lab scenarios. The validated 0.12.0
predecessor also passed all native tests, the doctest, rustdoc generation and
the optimized build. See [release notes](../docs/releases/v1.0.0.md) and
[release checklist](../docs/release-checklist.md).
