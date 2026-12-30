# router-connect-rs — Phase 1 (0.1.0)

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
connection alone. Host certificates, password+MFA and keyboard-interactive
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

## Next phases

- Generic command completion: pattern, timing, hybrid with independent deadlines
- Prompt discovery, echo verification, framing and ANSI/linefeed handling
- Separate vendor drivers: Linux, Arista EOS, FRR, SONiC
- Interactive jump/redispatch and verified session context stack
- SSH ProxyJump, key auth, structured responses, YAML integration

## Acceptance checklist
- [ ] cargo check --all-targets
- [ ] cargo test
- [ ] Correct host fingerprint accepted; wrong fingerprint rejected
- [ ] Valid password opens PTY and shell; incorrect password rejected
- [ ] Linux uname -a raw response
- [ ] Arista show version raw response
- [ ] Capture shows echo, output, prompt (device-dependent)
- [ ] Disconnect releases SSH session
