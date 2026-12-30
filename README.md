# router-connect-rs — Phase 1 (0.1.2)

Standalone Rust library plus CLI diagnostics for an authenticated interactive
SSH PTY session. The transport preserves data and extended-data bytes; the
CLI uses a bounded idle-based capture only to inspect the stream. It does NOT
detect, strip or verify prompts/echoes. No vendor assumptions are embedded.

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
No compiler or permitted dependency download was available in the creation
workspace, so compilation and device tests are pending.

## Host authenticity

Pin one or more SHA256 host fingerprints independently verified on the target.
For a Linux target, from its trusted console, e.g.:

    sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub

Replace the example fingerprint below with the verified value. If the server
negotiates a different key, verify and supply that key's fingerprint as well
using another --fingerprint. Never trust a scan of an unverified network
connection alone. Host certificates, SSH agent, password+MFA and keyboard-interactive
authentication are out of scope for phase 1.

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

## Next phases

- Generic command completion: pattern, timing, hybrid with independent deadlines
- Prompt discovery, echo verification, framing and ANSI/linefeed handling
- Separate vendor drivers: Linux, Arista EOS, FRR, SONiC
- Interactive jump/redispatch and verified session context stack
- SSH ProxyJump, agent auth, structured responses, YAML integration

## Acceptance checklist
- [ ] cargo check --all-targets
- [ ] cargo test
- [ ] Correct host fingerprint accepted; wrong fingerprint rejected
- [ ] Valid password opens PTY and shell; incorrect password rejected
- [ ] Linux uname -a raw response
- [ ] Arista show version raw response
- [ ] Capture shows echo, output, prompt (device-dependent)
- [ ] Disconnect releases SSH session

## BDD regression tests

See [tests/README.md](tests/README.md) for the Cucumber suite, opt-in SSH lab
scenarios and Allure reports. Offline tests run with `cargo test --test cucumber`.
