# Public API and release contract

## Version 1.2 update

The v1.0 scope below is historical where superseded by this update.
`CliTransport::connect_keyboard_interactive` explicitly selects password-based
keyboard-interactive SSH authentication; no implicit fallback or MFA response.
`VendorSession::enter_privileged` explicitly selects a vendor-verified
noninteractive privileged mode transition. EOS supports this path and global
configuration-mode transitions. New VendorDriver hooks have default
implementations; the existing AuthMethod and CliMode variants are unchanged.
Existing session manager and registry authentication options remain unchanged.

The 1.0.0 public API contract establishes the initial stable interface. The
crate is prepared for manual publication on crates.io.
The supported workflow is an application importing the library from crates.io,
Git or a local checkout, and the diagnostic CLI. No implicit network operations occur
while constructing options or plans.

## Layers

| API | Ownership and purpose |
| --- | --- |
| `CliTransport` / `ConnectConfig` / `AuthMethod` | Authenticated SSH PTY and raw reads/writes; caller owns framing |
| `TerminalParser` / `EchoCapture` / `PromptTracker` | Incremental stream interpretation and explicit prompt discovery |
| `CommandSession` / `CommandOptions` / `CommandResult` | One in-flight command per PTY, framing and capture |
| `VendorDriver` / `VendorSession` | Vendor preparation, mode, pager and context transitions |
| `JumpPlan` / `DialogPlan` / `DialogStep` | Explicit nested CLI and bounded in-band interaction |
| `SessionManager` / `SessionJob` / `SessionReport` | Bounded independent parallel sessions with structured outcomes |
| `SessionRegistry` / `RegistryOptions` / `RegistrySnapshot` | Named persistent sessions; explicit lifecycle |

Use the crate-root re-exports and documented vendor modules. At 1.0 all public
items are subject to SemVer; public enum variants, fields, trait requirements,
method signatures and established CLI flags must not be changed incompatibly
in a minor release. New optional features and new functionality can be
introduced without changing existing defaults. Internal implementation may
change without breaking those contracts. The interface is frozen for the 1.x
compatibility line; this does not assert that every downstream integration
has already been tested.

## Error and state semantics

- A validation error is an ordinary `Result::Err`, before application-command
  bytes are sent. Connection settings are validated before DNS or credential
  collection in the CLI. A persistent operation may first perform its passive
  boundary check; unexpected bytes invalidate reuse even before command I/O.
- Once a command send is attempted, `CommandResult` retains framing outcome
  and bounded partial capture. A write error may still have sent bytes.
- `CompletionReason` describes framing, not device exit code. The optional
  driver-specific device error is a conservative classification.
- `Ready` means a known logical prompt and the required quiet period were
  observed; it is not proof of device health or command semantic success.
  `NeedsResync` forbids further commands. `Closed` is terminal. Reconnect is
  explicit, and never replays a command.
- Prompt-only mode can return early; timing can return partial results.
  Persistent reuse requires Hybrid and verified echo. No concurrency on one
  PTY, and no automatic privilege changes or implicit confirmation responses.
- A jump context is published only after independent exact-prompt confirmation;
  a nested SSH client's host authentication is separately caller-managed.
- Secret-bearing dialog results expose metadata only. The underlying buffers
  are not zeroized; the device may log or later emit secrets. Keep credentials
  out of command strings, logs and process arguments.
- Cleanup is bounded, explicit and best effort; Drop cannot await cleanup.
  A connection setup failure after channel creation gets up to two additional
  seconds for disconnect; pre-channel failure/cancellation relies on dropping
  the russh handle. Disconnect is not confirmation of remote process exit.

## CLI contracts

`--execute <vendor>` uses prompt-aware execution; raw capture remains the
default for compatibility. `--strict-device-errors` is an explicit opt-in
with `--execute`: a recognized device error gives a nonzero process status
after safe requested configuration/context return and disconnect. Default
framed rejection reporting and exit behavior remain unchanged. No general
remote exit-code inference is promised. Diagnostics are intended for humans,
not a stable machine-readable serializer; use the Rust API for structured
results.

## Bounds and validation

- Verified OpenSSH SHA256 fingerprints are unpadded canonical base64. The
  caller independently verifies fingerprints; no trust-on-first-use.
- Startup queue before PTY/shell acknowledgement: at most 8 MiB / 4096
  nonempty data events. Output command capture uses configurable TerminalLimits
  (8 MiB raw / 16 MiB normalized text / 65536 line columns by default).
- Positive connection/write/disconnect budgets and checked deadline arithmetic.
  Zero-duration transport reads only consume already buffered startup events
  or report closed/timeout; they never wait for wire data.
- PTY dimensions 1..=65535; conventional printable terminal names up to
  128 bytes. CLI prompts are canonicalized using trailing ASCII spaces/tabs.
- Limits apply to each operation/capture, not process-wide RSS. A caller is
  responsible for sensible concurrent session counts and retaining results.

## Explicit non-goals for 1.0

Native SSH keyboard-interactive and MFA, agent forwarding, direct-tcpip
ProxyJump, SSH certificates, a full VT screen emulator, generic command
semantic/exit-code inference, automatic connection pooling/recovery, and
universal live validation of all vendor profiles are outside this first
stable scope. Linux and Zebra-RS are the live lab reference devices; other
drivers have embedded fixture coverage only unless independently verified.
