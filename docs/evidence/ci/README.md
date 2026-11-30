# Agent Lens Windows CI evidence

## Checklist

1. [x] Read the [Rust check script](../../../scripts/check-rust.ps1#L25) and the [R0C Windows build evidence](../r0c/README.md#windows-build-loop). Record this checklist before adding the workflow.
2. [x] Add one [Windows Rust job](../../../.github/workflows/rust.yml#L16) for pull requests targeting `main` and pushes to `main`.
3. [x] Put the [locked dependency fetch](../../../.github/workflows/rust.yml#L31) before the existing script so its offline Cargo commands can use the fetched dependencies.
4. [x] Review the workflow YAML and record the passing local offline Rust checks in [checks.txt](checks.txt).
5. [x] Document the workflow and the first hosted run checks under `NEEDS_CLAUDE`.

## Workflow

`Windows Rust checks` runs on `windows-latest` with read-only repository contents access. It cancels superseded runs of the workflow on the same ref. Rustup uses `rust-toolchain.toml` to select the pinned toolchain. The cache covers the Cargo registry, Cargo Git dependencies and `target`, keyed by runner OS, architecture, `Cargo.lock` and `rust-toolchain.toml`.

The job fetches locked dependencies before running the existing script for dependency directions, formatting, all-feature Clippy and the locked debug build. It then runs `cargo test --workspace --locked`. [Workflow](../../../.github/workflows/rust.yml)

## Local verification

The workflow YAML was reviewed manually for indentation, trigger filters, the job and step structure, expressions and command order. Local verification used the installed toolchain and cached dependencies.

| Check | Result |
| --- | --- |
| Pinned Rust toolchain and components | Exit 0, Rust 1.99.1 MSVC with Clippy and rustfmt. [Output](checks.txt#L3) |
| `cargo fetch --locked --offline` | Exit 0. [Output](checks.txt#L17) |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` | Exit 0 for dependency directions, formatting, Clippy and the locked build. [Output](checks.txt#L20) |
| `cargo test --workspace --offline` | Exit 0, zero registered Rust tests. [Output](checks.txt#L29) |
| `cargo test --workspace --offline --locked` | Exit 0, zero registered Rust tests. [Output](checks.txt#L87) |

## NEEDS_CLAUDE

1. Open the PR against `main` and confirm `Rust CI` starts exactly one job, `Windows Rust checks`, on a Windows runner.
2. On the first hosted run, confirm rustup selects Rust 1.99.1 with Clippy and rustfmt, and that `cargo fetch --locked` succeeds on a cold cache, including the pinned Rune Git dependencies.
3. Confirm dependency directions, formatting, Clippy, the locked build and workspace tests all pass. Check that the cache saves on a miss and restores on a subsequent run with the same key and eligible cache scope.
4. Verify that the required check on `main` matches the check name GitHub reports for `Windows Rust checks` so auto-merge waits for it. On a later push to `main`, confirm the workflow also runs there.
