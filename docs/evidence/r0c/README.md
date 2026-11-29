# Agent Lens R0C evidence

## Plan and checklist

1. [x] **Done.** Resolve OS-local config and data paths. Version settings, approved roots, profiles and navigation anchors separately from the derived catalog and ledger. Keep provider transcripts and credentials in provider homes and draft and attachment contents in memory. The verifier passed clean startup, upgrade from retained version 1, and replay after an interrupted migration. [Paths](../../../crates/storage/src/database.rs#L46) · [Migrations](../../../crates/storage/src/database.rs#L282) · [Restart output](checks.txt#L521)
2. [x] **Done.** Give the runtime one bounded writer. Persist generation, cursor, catalog and ledger in one transaction. Expose busy, inaccessible, incompatible-schema and recoverable cache states. The verifier preserved data through a failed transaction, rebuilt the damaged cache and observed zero send acknowledgments for a busy metadata write. [Writer](../../../crates/storage/src/writer.rs#L65) · [Cache transaction](../../../crates/storage/src/database.rs#L468) · [Recovery output](checks.txt#L528)
3. [x] **Done.** Measure incremental compile and link, document the build profiles, and gate Agent Lens fixture and diagnostic entrypoints. The Windows baseline measured 7.371 s for an incremental desktop-only rebuild. The locked release built in 3m 43s. It rejected all four developer CLI probes, and Cargo rejected all three developer examples without the feature. [Profile](../../../Cargo.toml#L17) · [Feature gate](../../../apps/desktop/src/main.rs#L3) · [Release output](checks.txt#L263) · [Release probes](checks.txt#L477)
4. [x] **Done.** Document the sanitized loader and capture conventions. Pin the lockfile and add format, lint, build and dependency-direction checks. The fixed navigation replay produced two byte-identical trees with the expected keys, and the lockfile hash stayed fixed. [Fixture commands](#sanitized-fixtures-and-captures) · [Repo check](../../../scripts/check-rust.ps1#L25) · [Capture output](checks.txt#L545)

## Storage boundary

The desktop resolves app directories with `directories 6.0.0` using the `agent-lens` project name. Windows resolves Local App Data through the OS known folder API. The storage verifier injects separate directories under a disposable `tempfile` directory inside `target/`. [Directory resolver](../../../crates/storage/src/database.rs#L46) · [Desktop startup](../../../apps/desktop/src/main.rs#L25) · [Verifier](../../../apps/desktop/examples/r0c-verify.rs#L26)

| Platform | Config directory | Retained database directory | Derived cache directory |
| --- | --- | --- | --- |
| Windows | `%LOCALAPPDATA%\agent-lens\config` | `%LOCALAPPDATA%\agent-lens\data` | `%LOCALAPPDATA%\agent-lens\cache` |
| macOS | `~/Library/Application Support/agent-lens` | `~/Library/Application Support/agent-lens` | `~/Library/Caches/agent-lens` |
| Linux | `${XDG_CONFIG_HOME:-~/.config}/agent-lens` | `${XDG_DATA_HOME:-~/.local/share}/agent-lens` | `${XDG_CACHE_HOME:-~/.cache}/agent-lens` |

The config path is reserved. Preferences live in `retained.sqlite3` with approved roots, profile metadata and view anchors. Version 1 creates settings and roots. Version 2 adds profiles and anchors. The independently versioned `derived.sqlite3` holds source generations and cursors, catalog session IDs and ledger event counts. Bundled SQLite avoids a system SQLite library dependency. Migrations apply ordered SQL and `PRAGMA user_version` inside one immediate transaction. [Storage dependencies](../../../crates/storage/Cargo.toml#L8) · [Retained v1](../../../crates/storage/src/schema/retained-v1.sql#L1) · [Retained v2](../../../crates/storage/src/schema/retained-v2.sql#L1) · [Cache v1](../../../crates/storage/src/schema/cache-v1.sql#L1) · [Migration runner](../../../crates/storage/src/database.rs#L282)

The cache accepts metadata for an upstream-approved source identified by an opaque ID. Each replacement compares the expected generation and cursor with the stored position, then commits the cursor, catalog and ledger together. A new generation can start at a lower cursor. A current generation must advance. Each snapshot permits up to 4,096 catalog rows and 4,096 ledger rows. Provider transcripts and credentials stay in provider homes. Drafts, attachments, queued prompts and approval input stay in runtime memory. R0C verifies storage through the runtime boundary using synthetic metadata. [Typed storage contract](../../../crates/storage/src/lib.rs#L94) · [Cache transaction](../../../crates/storage/src/database.rs#L468) · [Privacy policy](../../plan/14-security.md)

The runtime owns one SQLite thread and an eight-entry request queue. It drains accepted work on orderly shutdown. An accepted queue request returns a completion after the operation. A successful metadata commit and a provider send receipt use separate APIs. Recovery is available through the runtime projection and a sanitized terminal diagnostic. An incompatible schema is preserved. A busy operation can be retried. An inaccessible database reports its recovery status. Damage to the derived cache leaves retained data accessible. Explicit reset verifies damage and uses an exclusive app cache lock before removing the derived database and its sidecars. Replay of approved metadata rebuilds it. [Writer](../../../crates/storage/src/writer.rs#L65) · [Runtime startup](../../../crates/runtime/src/client.rs#L192) · [Provider receipts](../../../crates/runtime/src/supervisor.rs#L272) · [Cache reset](../../../crates/storage/src/database.rs#L239)

## Windows build loop

Use the pinned Rust 1.99.1 MSVC toolchain, the lockfile and the bundled SQLite build. Default `dev` supplies the incremental iteration path. The optimized `perf` profile inherits the release defaults and enables limited debugging information. Distribution uses Cargo's optimized release defaults with the featureless locked workspace. [Toolchain](../../../rust-toolchain.toml#L1) · [Profile](../../../Cargo.toml#L17) · [Lockfile](../../../Cargo.lock#L116) · [MSVC flags](../../../.cargo/config.toml#L4)

```powershell
cargo build --workspace --offline --locked
cargo build --workspace --offline --locked --profile perf
cargo build --workspace --offline --locked --release
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/check-rust.ps1
```

The Windows MSVC baseline used `cargo build --package agent-lens --offline --locked --timings`. The first pass repopulated stale build artifacts in 71.205 s wall time. Updating only the desktop entrypoint's modification time and rerunning the same command recompiled and relinked that binary in 7.371 s wall time (Cargo reported 7.27 s). The measurement combines compilation and linking. The profile adds profiling symbols. It uses the existing linker and optimization defaults.

The repo check verifies direct workspace dependency directions across normal, build and dev edges, then runs format, all-feature lint and locked debug build checks. Supply `-DependenciesOnly` to run only the dependency check. [Repo check](../../../scripts/check-rust.ps1#L25)

## Sanitized fixtures and captures

Build with `dev-fixtures` to enable Rune's developer CLI and the R0B/R0C verifier targets. Explicit CLI invocations of that binary load the built-in synthetic shell scenes. Headless runs use the embedded font fallback and keep scene and playback state in memory. The R0C storage verifier supplies a disposable storage directory and synthetic session metadata. The R0B verifier supplies its own disposable worker environment marker. [Fixture entrypoint](../../../apps/desktop/src/main.rs#L3) · [Scenes](../../../crates/ui/src/lib.rs#L174) · [Desktop feature](../../../apps/desktop/Cargo.toml#L8) · [Worker feature](../../../crates/runtime/Cargo.toml#L18)

```powershell
cargo build -p agent-lens --offline --locked --features dev-fixtures
target/debug/agent-lens.exe --scene fresh --size 420x760 --scale 1 --theme dark --snap target/r0c-fresh.png --tree target/r0c-fresh.json
target/debug/agent-lens.exe --scene fresh --size 420x760 --scale 1 --theme dark --fps 60 --script docs/evidence/r0a/navigation.json --at mark:returned --tree target/r0c-navigation.json
cargo run -p agent-lens --offline --locked --features dev-fixtures --example r0c-verify
```

Build the R0B process fixtures with their explicit feature and run the verifier against the disposable worker.

```powershell
cargo build --workspace --examples --offline --locked --features dev-fixtures
$env:AGENT_LENS_R0B_UNAPPROVED = 'parent fixture only'
target/debug/examples/r0b-verify.exe process target/debug/examples/r0b-worker.exe
```

For each baseline, name the scene and script revision, platform and renderer, logical dimensions and scale, theme, and exact time or named checkpoint. Use the virtual replay clock, a fixed frame rate, and existing element keys when comparing semantics. The R0C baseline reuses the shell and navigation script from base `e9ae2fe` with Rune `15041b21d7f9728c9c9284be4871d6c0924f11b9`. It starts in `fresh` at 420 × 760 logical points, scale 1, dark theme and 60 fps. The `returned` checkpoint is at 2.60 s. The captured tree includes `projects-trigger`, `agents-trigger`, `export-tool` and `composer`. The verifier records the platform, GPU, script hash and both output hashes. Store fresh captures under `target/`. [Replay script](../r0a/navigation.json) · [Capture and key checks](verify.ps1#L82)

Release builds without `dev-fixtures` reject fixture and diagnostic CLI arguments before opening storage. The pinned Rune dependency also has opt-in native environment diagnostics, including `RUNE_GPU_LOG` and loopback interaction timing via `RUNE_PERF=1`. The fixture verifier turns interaction timing off before replay. [Production entrypoint](../../../apps/desktop/src/main.rs#L13) · [Capture settings](verify.ps1#L84)

## Verification

Windows x64 build 26300 ran the required commands offline with Rust 1.99.1 MSVC. To reproduce from the worktree root, run the verifier script. [Full check log](checks.txt)

```powershell
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File docs/evidence/r0c/verify.ps1
```

| Check | Result | Output |
| --- | --- | --- |
| `cargo fmt --all -- --check` | Exit 0 | [Log](checks.txt#L4) |
| `cargo clippy --workspace --all-targets --offline -- -D warnings` | Exit 0 | [Log](checks.txt#L7) |
| `cargo test --workspace --offline` | Exit 0, zero registered Rust tests | [Log](checks.txt#L192) |
| `cargo build --workspace --offline --locked` | Exit 0, 11.25 s | [Log](checks.txt#L258) |
| `cargo build --workspace --offline --locked --release` | Exit 0, 3m 43s | [Log](checks.txt#L263) |
| `scripts/check-rust.ps1 -DependenciesOnly` | Exit 0 | [Log](checks.txt#L473) |
| Release CLI and example probes | Expected exits 2 and 101 | [Log](checks.txt#L477) |
| All-feature Clippy | Exit 0 | [Log](checks.txt#L512) |
| R0C storage verifier | Exit 0, all restart and recovery scenarios passed | [Log](checks.txt#L521) |
| Fixed Rune navigation replay | Both runs exited 0 on AMD Radeon DX12. Both trees hashed to `7E723D83601BA15995BDF64F19E10C0BE4A87A4F8F0B82147CAE24251044C254`. | [Log](checks.txt#L545) |
| Feature-enabled examples and R0B process regression | Exit 0. Fixture marker and child environment checks passed, along with graceful, escalated, uncertain and failed-start cases. | [Log](checks.txt#L574) |

## R1 handoff

1. **Toolkit.** Rune remains the approved shell, pinned to `15041b21d7f9728c9c9284be4871d6c0924f11b9`. [Workspace pin](../../../Cargo.toml#L9) · [Shell evidence](../r0a/README.md)
2. **Windows build.** Use the locked MSVC debug and release commands above. Bundled SQLite is part of the native build. [Build loop](#windows-build-loop)
3. **OS compatibility.** Windows DX12 and WARP are recorded in R0A. macOS Metal and Linux Vulkan still require native runner evidence. The path table states the intended platform locations. [OS evidence](../r0a/README.md#gpu-and-scrolling) · [Path table](#storage-boundary)
4. **Process capability.** The Windows fixture verified exact ownership, typed argv, independent stdio, graceful shutdown and owned-tree cleanup. macOS and Linux process controls require their own verification. [Process evidence](../r0b/README.md#platform-gates)
5. **Storage schema.** Use the typed write queue and expected generation/cursor contract. Restore anchors by stable IDs and rebuild derived snapshots from upstream-approved history. [Storage boundary](#storage-boundary)
6. **Fixtures.** Use the explicit feature, synthetic scenes, replay commands and disposable storage verifier above. [Fixture commands](#sanitized-fixtures-and-captures)

## NEED_FETCH

None. The locked Windows checks resolved from the offline cache.

## NEEDS_CLAUDE

None for Windows R0C verification. The R1 handoff records the inherited macOS and Linux evidence gaps.
