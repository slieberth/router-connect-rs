# Zebra-RS SSH integration lab — v0.6.0–v0.7.0

This lab provides a real routing CLI in addition to the deterministic embedded
Rust SSH fixture. The original Zebra-RS and BNG Blaster containers are left
unchanged. The tested VM is Ubuntu 24.04 ARM64; the locally available base
image is `zebra-rs-local:26.12.4`.

## Architecture

```mermaid
flowchart TD
    A[router-connect-rs / generic network-cli] -->|SSH PTY, loopback port 2222| B[OpenSSH]
    B -->|ForceCommand| C[Native /usr/bin/vty]
    C -->|Abstract Unix socket| D[Zebra-RS daemon]
```

`vtyctl vtysh` is a noninteractive FRR compatibility command in this image.
The native interactive executable is `/usr/bin/vty`, with operational prompt
`zebra-lab>` and configuration prompt `zebra-lab#`. The daemon listens on the
abstract Unix socket `@zebra-rs/vty`.

## Build the lab image

Requires an existing local base image and an existing SSH key pair authorized
only for the intended lab account. Do not copy private keys into containers or
Git. The following files belong in a separate lab directory, for example
`~/bngblaster-lab/zebra-rs-ssh-lab`.

**Dockerfile**

```dockerfile
FROM zebra-rs-local:26.12.4

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y \
        --no-install-recommends openssh-server less \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -s /bin/sh tester \
    && mkdir -p /run/sshd /etc/ssh/hostkeys

COPY sshd_config /etc/ssh/sshd_config_lab
COPY entrypoint.sh /entrypoint.sh
RUN chmod 755 /entrypoint.sh

EXPOSE 22
ENTRYPOINT ["/entrypoint.sh"]
CMD []
```

The `less` dependency is required by the native CLI for paged show output.
This original image runs vty unprivileged. For the v0.7.0 mode tests, apply
the [privileged lab update](#privileged-lab-update-for-v070-mode-tests) below
before building and launching.

**sshd_config**

```text
Port 22
ListenAddress 0.0.0.0
HostKey /etc/ssh/hostkeys/ssh_host_ed25519_key
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
AuthenticationMethods publickey
PermitEmptyPasswords no
UsePAM yes
StrictModes yes
AuthorizedKeysFile /etc/ssh/lab_authorized_keys
AllowUsers tester
PermitTTY yes
DisableForwarding yes
X11Forwarding no
ForceCommand /usr/bin/vty
PrintMotd no
PrintLastLog no
LogLevel VERBOSE
```

**entrypoint.sh**

```bash
#!/bin/bash
set -euo pipefail

mkdir -p /run/sshd /etc/ssh/hostkeys
HOST_KEY=/etc/ssh/hostkeys/ssh_host_ed25519_key

if [ ! -f "$HOST_KEY" ]; then
    ssh-keygen -q -t ed25519 -N "" -f "$HOST_KEY"
fi

install -o root -g root -m 644 \
    /run/lab_authorized_keys \
    /etc/ssh/lab_authorized_keys

/usr/sbin/sshd -t -f /etc/ssh/sshd_config_lab

echo "Starting Zebra-RS..."
/usr/bin/zebra-rs &
ZEBRA_PID=$!

echo "Starting OpenSSH server..."
/usr/sbin/sshd -D -e -f /etc/ssh/sshd_config_lab &
SSH_PID=$!

cleanup() {
    kill "$ZEBRA_PID" "$SSH_PID" 2>/dev/null || true
    wait || true
}
trap cleanup EXIT
trap 'exit 0' TERM INT
wait -n "$ZEBRA_PID" "$SSH_PID"
```

Build and launch from the lab directory:

```bash
sudo docker build -t zebra-rs-ssh-lab:26.12.4 .

sudo docker run -d \
    --name zebra-ssh-lab \
    --hostname zebra-lab \
    --init \
    --cap-add NET_ADMIN \
    --cap-add NET_BROADCAST \
    -p 127.0.0.1:2222:22 \
    --mount "type=bind,source=$HOME/.ssh/bdd_lab_ed25519.pub,target=/run/lab_authorized_keys,readonly" \
    --mount type=volume,source=zebra-ssh-hostkeys,target=/etc/ssh/hostkeys \
    zebra-rs-ssh-lab:26.12.4

sudo docker logs --tail 50 zebra-ssh-lab
```

Use a different existing public-key filename if necessary. Only the public key
is mounted. Persistent host keys live in the named volume, not in this repo.
The two additional capabilities match the functional runtime container and
the daemon executable's file capabilities. Running with only NET_ADMIN
failed with `Operation not permitted`; privileged mode is unnecessary for
the observed CLI tests. This is a local CLI lab, not a production SSH
deployment or a full routing control/data-plane validation.

When rebuilding, remove only the lab container before re-running the launch
command (`sudo docker rm -f zebra-ssh-lab`); leave the host-key volume and the
original runtime/containerlab topology intact.

## SSH and command engine tests

Read the host fingerprint through the trusted local Docker console:

```bash
FINGERPRINT=$(sudo docker exec zebra-ssh-lab \
    ssh-keygen -lf /etc/ssh/hostkeys/ssh_host_ed25519_key.pub \
    | awk '{print $2}')

printf '%s\n' "$FINGERPRINT"

ssh -tt -o IdentitiesOnly=yes \
    -i "$HOME/.ssh/bdd_lab_ed25519" \
    -p 2222 tester@127.0.0.1
```

Compare the SSH host key prompt with the locally verified fingerprint before
accepting it. Use the same verified fingerprint for router-connect-rs.

From the router-connect-rs checkout:

```bash
rc_zebra() {
    "$HOME/router-connect-rs/target/debug/router-connect" \
        --host 127.0.0.1 --port 2222 --username tester \
        --fingerprint "$FINGERPRINT" \
        --key "$HOME/.ssh/bdd_lab_ed25519" "$@"
}

rc_zebra --execute network-cli --completion hybrid \
    --hybrid-quiet-ms 300 --command 'show ip route'

rc_zebra --execute network-cli --completion hybrid \
    --command 'show invalid-command'

rc_zebra --execute network-cli --completion hybrid \
    --columns 80 --rows 5 --timeout 5 --command 'show ip route'
```

Do not use `--prepare` with the generic profile. Junos-specific preparation
commands have not been verified against Zebra-RS.

## Observed results

Manual tests on the Ubuntu ARM64 lab VM, 2026-12-30, using Zebra-RS 26.12.4
and router-connect-rs v0.6.0:

| Test | Result | Echo | Final prompt | Session state | Elapsed |
| --- | --- | --- | --- | --- | --- |
| Manual SSH login / exit | Success | n/a | `zebra-lab>` | n/a | n/a |
| `show ip route`, hybrid | PromptAndIdle | Verified | true | Ready | 338 ms |
| `show invalid-command`, hybrid | PromptAndIdle | Verified | true | Ready | 321 ms |
| `show ip route`, 80x5 PTY, 5 s budget | DeadlineExceeded | Verified | false | NeedsResync | 5002 ms |

The successful route payload contained the routing table only, without the
command echo or final prompt. Route markers such as `>` and `*` did not
trigger premature prompt completion.

The invalid command returned `% No such command: show invalid-command`.
Transport/framing succeeded, but the device rejected the command. Do not
interpret a successful framing result as device success.

The small PTY caused a partial routing table ending in a `:` pager marker,
followed by the controlled timeout. Automatic pager continuation is not
implemented; do not reuse the incomplete session or blindly transmit another
command. The CLI closes its test connection. Increasing PTY height can avoid
pagination for short output but cannot guarantee unpaged output in general.

Before installing `less`, a command had a successful immediate prompt match
but returned `less: command not found`. The image was rebuilt with `less` and
the hybrid test then succeeded. Immediate prompt-only completion is
intentionally marked NeedsResync until a safe boundary has been established.

Manual native CLI tests also confirmed the mode sequence
`hostname>` → `configure` → `hostname#` → `exit` → `hostname>`.
Automatic command-engine prompt renegotiation has not yet been implemented.

## Open follow-up work

- v0.6.1: dedicated Zebra-RS vendor driver and opt-in real-device BDD tests.
- v0.6.2: pager detection and continuation, with mock tests first. Test
  whether the installed native CLI honors `PAGER=cat`; a native disable
  command has not yet been established. A bare colon is not sufficient
  evidence to identify a pager in arbitrary output.
- v0.7.0: explicit mode management and prompt renegotiation.

No new runtime behavior or live automated test suite is introduced by this
documentation.

## v0.6.1 validation commands

The observed results above are the v0.6.0 manual baseline. The dedicated
driver is now selectable as `--execute zebra-rs`. For the new automated
live scenarios, use the commands in [tests/README.md](../tests/README.md#zebra-rs-driver-and-opt-in-lab-bdd-061).
The v0.6.1 lab run passed all 3 live scenarios (27 steps). Pager handling
and mode changes were introduced in the subsequent versions.

## Observed VT100 pager interaction and v0.6.2

The recorded native pager uses these byte sequences (ESC written as
`\x1b`):

- Enter: `\x1b[?1h\x1b=`
- More: `:\x1b[K` at the active line
- Next page begins with CR + `\x1b[K` (erase pager marker)
- Final page: `\x1b[7m(END)\x1b[m\x1b[K`
- Exit: CR + `\x1b[K\x1b[?1l\x1b>\x1b[?2004h` and the router prompt

The manual trace returned the complete table after two space responses.
The opt-in driver sends `q` only if END remains quiet, never to an already
visible router prompt. The terminal transcript does not independently
establish which key ended the final page. Retest the new automatic path:

```bash
rc_zebra --execute zebra-rs --completion hybrid --pager \
    --columns 80 --rows 5 --timeout 15 --command 'show ip route'
```

The previous timeout behavior without pager opt-in remains a regression case.

## v0.7.0 configuration mode cycle

The manual v0.6.0 observation of `zebra-lab>` / `zebra-lab#` is now modeled
as an explicit enter/show/exit sequence on a single authenticated session:

```bash
rc_zebra --execute zebra-rs --completion hybrid \
    --enter-config --exit-config --command 'show'
```

Run only against the clean lab. The command reports a confirmed Configuration
prompt before executing show and a confirmed Operational prompt when explicitly
leaving. Both mode transitions require a verified echo, a quiet exact target
and a second independent matching prompt before reuse. No configuration edits,
commit, discard or password response are sent. Validate with the new
`@mode` live BDD scenario.

## Privileged lab update for v0.7.0 mode tests

The native CLI requested `Root password:` when `configure` was sent as the
unprivileged tester. The original transition failed with DeadlineExceeded
and NeedsResync, without sending a password or application command. A direct
root CLI in the same container confirmed that configuration mode works.

For the disposable, loopback-only test lab, authorize the existing key-based
tester to execute the native vty as root **inside the container**. No SSH
root login, password authentication or root password is needed. A root vty
may offer shell execution or other privileged functions; this is explicitly
not a production access boundary. Do not mount the Docker socket, host
filesystem, private keys or other sensitive paths, expose the lab externally,
or add unrestricted sudo permissions.

From the original lab directory, apply the following changes **once**:

```bash
cd ~/bngblaster-lab/zebra-rs-ssh-lab
sed -i 's/openssh-server less/openssh-server less sudo/' Dockerfile

cat > zebra-vty.sudoers <<'SUDOERS'
tester ALL=(root) NOPASSWD: NOSETENV: /usr/bin/vty ""
SUDOERS

cat >> Dockerfile <<'DOCKERFILE'

COPY zebra-vty.sudoers /etc/sudoers.d/zebra-vty

RUN chmod 0440 /etc/sudoers.d/zebra-vty \
    && visudo -cf /etc/sudoers
DOCKERFILE

sed -i 's|^ForceCommand /usr/bin/vty$|ForceCommand /usr/bin/sudo -n /usr/bin/vty|' sshd_config

sudo docker build -t zebra-rs-ssh-lab:26.12.4 .
```

The sudoers rule permits just the named command without arguments; the vty
itself is still privileged. Keep `PermitRootLogin no`, key-only SSH and the
loopback port binding unchanged. Remove only the existing lab container
and recreate it using the launch command above. Keep the host-key volume,
which preserves the pinned fingerprint. Do not repeat these edits if already
applied. Run the normal SSH, mode and pager regression tests after a rebuild.

### v0.7.0 manual validation

Observed on the Ubuntu ARM64 VM with the updated lab image:

| Test | Result | Final prompt | Session state | Elapsed |
| --- | --- | --- | --- | --- |
| `configure → show → exit` | Both transitions Confirmed; show PromptAndIdle, echo Verified | `zebra-lab>` | Ready | 336 ms (show only) |
| `show ip route`, 80×5 PTY, opt-in pager | PromptAndIdle, 2 advances, 1 quit; complete routing table | `zebra-lab>` | Ready | 1268 ms |

The configuration display was empty, as expected for this unconfigured lab.
The mode transition timings are not included in the reported 336 ms command
elapsed time. The pager result confirms that the updated SSH force command
is compatible with the observed pager protocol. These are manual results;
run the complete live BDD suite before the release checkpoint.

Interactive password authentication *inside* the router CLI is a separate
future requirement from SSH authentication. No default credential submission
or automatic answering of unknown interactive dialogs is provided.
