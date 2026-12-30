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
The test helper interprets the existing diagnostic escape format only for
these assertions; it is not our forthcoming Terminal Parser.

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
