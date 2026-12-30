# Release checklist — v1.0.0 and subsequent releases

## 1. Verified predecessor

The v0.12.0 Ubuntu ARM64 release-check output shows:

- [x] Locked dependency and all-target check passed.
- [x] Native, embedded SSH and BDD regression passed.
- [x] 100 offline scenarios, 539 steps passed.
- [x] Doctest and rustdoc generation passed.
- [x] Optimized CLI build and version smoke test passed.
- [x] Predecessor toolchain recorded (rustc / Cargo 1.101.0).

These checks establish the baseline, not the qualification of a new commit.

## 2. Integrate the complete tested lineage

- [ ] Commit and push v0.12.0 (including Cargo.lock); create its annotated tag.
- [ ] Verify the candidate ancestry against origin/main. The feature branches
  are stacked; integrate the complete tested lineage rather than cherry-picking
  the final patch. Use a pull request or verified fast-forward merge only.
- [ ] Run the release gate again on the integrated v0.12.0 main commit
  and confirm its hosted CI run. Resolve conflicts or failures before proceeding.

## 3. Final 1.0.0 qualification

- [ ] Apply the 1.0.0 release metadata/documentation patch.
- [ ] Run `cargo check --all-targets` once to refresh the tracked Cargo.lock
  root version; inspect the lockfile diff and commit it with the version change.
- [ ] Run `bash scripts/release-check.sh`: locked dependencies, all targets,
  native tests, embedded real SSH fixtures, 100 offline BDD scenarios,
  doctests, rustdoc and optimized binary build.
- [ ] Confirm no test is skipped and no real device is required by CI.
- [ ] Inspect Allure summary; do not share live transcripts or secret data.
- [ ] Run ARM64 lab regressions independently: `rc_bdd_zebra`,
  `rc_bdd_jump`, `cargo run --example concurrent_lab -- 1`,
  `cargo run --example concurrent_lab -- 3`,
  `cargo run --example persistent_lab`, `cargo run --example dialog_lab`.
- [ ] Confirm Linux SSH password and private-key login still work.
- [ ] Review the public API contract and remaining limitations.
- [ ] Push the 1.0.0 commit; confirm hosted CI for that exact commit.
- [ ] Record toolchain, commit, test counts and known limitations.
- [ ] Create and push annotated v1.0.0 tag on the qualified main commit.
- [ ] Create the private repository's GitHub Release from
  `docs/releases/v1.0.0.md`; do not publish to crates.io.
- [ ] Review dependency security advisories and project licensing before
  any external publication (outside this private first stable release).

## 4. Rollback

A failed qualification stops the release. Preserve the failing logs, fix
forward on a branch and rerun. Do not silently move a published tag.
A previous validated Git tag is available for intentional rollback.
