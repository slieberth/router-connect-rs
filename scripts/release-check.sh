#!/usr/bin/env bash
# Offline, credential-free release gate; execute from any directory.
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
unset RC_BDD_LIVE RC_BDD_ZEBRA_RS RC_BDD_JUMP
export RC_BDD_NO_TRANSCRIPTS=1
if [[ -z "${RC_BDD_ALLURE_DIR:-}" ]]; then
    mkdir -p allure-results
    export RC_BDD_ALLURE_DIR="$(mktemp -d "$ROOT/allure-results/release.XXXXXX")"
else
    mkdir -p "$RC_BDD_ALLURE_DIR"
fi
if [[ -n "$(find "$RC_BDD_ALLURE_DIR" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
    echo "Release report directory must be empty: $RC_BDD_ALLURE_DIR" >&2
    exit 1
fi

trap 'echo "Release check failed. Partial reports: $RC_BDD_ALLURE_DIR" >&2' ERR

echo "=== Toolchain ==="
rustc --version
cargo --version
echo "=== Locked dependency and target check ==="
cargo check --locked --all-targets
echo "=== Native, embedded SSH, API and BDD regression ==="
cargo test --locked --all-targets
echo "=== Documentation examples ==="
cargo test --locked --doc
echo "=== API documentation ==="
cargo doc --locked --no-deps
echo "=== Optimized CLI build ==="
cargo build --locked --release --bin router-connect
cargo run --locked --release --bin router-connect -- --version
echo "Release gate passed. Allure metadata: $RC_BDD_ALLURE_DIR"
