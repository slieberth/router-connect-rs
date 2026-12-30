# Release checklist — v0.12.0 to v1.0.0

## 1. Candidate qualification

- [ ] Apply candidate changes on the validated feature branch.
- [ ] Run `cargo check --all-targets` once to refresh the tracked Cargo.lock
  root version; inspect the lockfile diff and commit it with the version change.
- [ ] Run `bash scripts/release-check.sh`: locked dependencies, all targets,
  native tests, embedded real SSH fixtures, 100 offline BDD scenarios,
  doctests, rustdoc and optimized binary build.
- [ ] Confirm no test is skipped and no real device is required by CI.
- [ ] Inspect Allure summary; do not share live transcripts or secret data.
- [ ] Push candidate branch; confirm the GitHub Actions workflow completes.
- [ ] Run ARM64 lab regressions independently: `rc_bdd_zebra`,
  `rc_bdd_jump`, `cargo run --example concurrent_lab -- 1`,
  `cargo run --example concurrent_lab -- 3`,
  `cargo run --example persistent_lab`, `cargo run --example dialog_lab`.
- [ ] Confirm Linux SSH password and private-key login still work.
- [ ] Review API contract and remaining limitations; review dependency
  security advisories and project licensing before any external publication.
- [ ] Record toolchain, commit, test counts and known limitations in release notes.

## 2. Integrate and tag

After all candidate checks pass, commit and push v0.12.0, then tag it.
The existing feature branches are stacked; inspect the diff against main
and integrate the complete tested lineage, not just the tip patch.
Use a pull request or a verified fast-forward merge (no force push).
Run the gate again on the integrated main commit and confirm CI.
Only then change the version to 1.0.0, update Cargo.lock and release notes,
and repeat the gate before creating an annotated stable tag. A version
number alone does not establish a stable release.

## 3. Rollback

A failed qualification stops the release. Preserve the failing logs, fix
forward on a branch and rerun. Do not silently move a published tag.
A previous validated Git tag is available for intentional rollback.
