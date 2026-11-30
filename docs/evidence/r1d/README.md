# R1D evidence

- Branch: `r1/phase-d`
- Worktree: `../agent-lens-wt-r1d`
- Base: `fb94965` (`origin/main`, R1C merged)
- Scope: Usage ledger, quota workers, `apps/desktop/src/features/usage`, `crates/storage` usage persistence, and additive `observation` usage/limit decoding (without modifying `features/projects`, `features/transcript`, R1B reducers in `crates/runtime/src/observation/session/`, R1C's observation files in `features/inspection/{agents,details,files}.rs`, or `crates/ui` tokens).

## Phase checklist

1. [x] Count provider-reported token categories using the source-specific rules. Deduplicate repeated responses, copied records, parent/child evidence, Codex cumulative vs per-turn observations, and replays after generation change. Backfill bounded historical aggregates by date, project, profile, provider, model, and lane as applicable.
2. [x] Present daily and scoped totals, an accessible chart and data table, model/effort provenance, context fill and capacity, and 5-hour/weekly limits with reset, provenance, age and unavailable states. Treat windows independently and keep tokens, context, and percentages as the displayed units.
3. [x] Add opt-in quota notifications for eligible active profiles using the thresholds and deduplication rules in the [limits design](../../plan/06-usage-and-limits.md#account-quotas-and-status-line-relay). Link each notification to its exact Usage scope.
4. [ ] Port Claude local Refresh limits to its own worker using `claude -p "/usage"` passed by argv to the verified native executable. The Phase E Windows probe on 2.1.330 observed zero model turns and decoded `usage_report.rate_limits.limits` for both windows. Prefer the verified structured shape and retain the recorded text fallback. Reverify the installed Rust app's signed-in route before enabling it. Gate scheduling and explicit refresh on a configured home and eligible CLI and keep a failed refresh from displacing a prior eligible sample. *(Offline worker, argv builder, structured + text decoders, eligibility gating, and prior-sample preservation implemented and verified against fake/fixture probes; live signed-in Windows route remains gated via `signed_in_route_verified: false` pending operator verification below.)*
5. [ ] Offer the consented Claude status-line relay as a fallback using allowlisted snapshot data, atomic writes, chaining, and reversible install. Preserve prior provider settings and behavior, detect concurrent edits or precedence conflicts, and remember declined consent. Keep quota samples scoped to the verified account/profile, provider bucket and window. *(Offline consent persistence, atomic install/chaining, allowlisted snapshot ingestion, concurrent-edit & precedence conflict detection, two-home isolation, and reversible uninstall implemented and verified against disposable fixture homes; live Claude CLI status-line session run remains pending operator verification below.)*

## Implemented files and anchors

- Observation additive usage/limit fields and timestamp helper:
  - `crates/runtime/src/observation/mod.rs:193-222` (`RateLimitWindow`, `RateLimitSnapshot`, additive `Default` fields on `Usage`)
  - `crates/runtime/src/observation/claude.rs:319` (`response_usage` decoding `ephemeral_5m_input_tokens` and `ephemeral_1h_input_tokens`)
  - `crates/runtime/src/observation/codex.rs:686`, `codex.rs:773`, `codex.rs:948` (`observed_usage`, `usage`, `timestamp_order_key`, `last_usage_includes_reasoning`, normalized `rate_limits`)
- Usage ledger, quota tracker, refresh probe worker, status-line relay, and worker orchestration:
  - `crates/runtime/src/usage/ledger.rs:12`, `:186`, `:246`, `:301-475` (`DayKey` local rollover + `Unknown`, `TokenCounts`, `ContextFill`, `ModelEffortProvenance`, `UsageLedger`, `apply_change`, `ingest_page`, `summarize_entries`)
  - `crates/runtime/src/usage/quota.rs:12`, `:55`, `:135`, `:183`, `:271-347` (`QuotaWindowKind`, `QuotaScope`, `QuotaAlert`, `QuotaTracker` independent windows, staleness, reset expiry, jump/reset watermark dedup)
  - `crates/runtime/src/usage/refresh.rs:17`, `:84`, `:91`, `:135`, `:204`, `:280` (`CLAUDE_USAGE_ARGV`, `.exe`-only `resolve_claude_executable`, `check_eligibility`, `run_refresh_probe`, `decode_usage_probe_output`)
  - `crates/runtime/src/usage/relay.rs:23`, `:156`, `:235`, `:312`, `:358`, `:386`, `:456`, `:517`, `:573` (`RelaySnapshot`, chaining command builder, `install_relay`, `uninstall_relay`, `decline_relay`, `parse_relay_stdin`, `process_relay_stdin`, `read_profile_snapshots`, `atomic_write`)
  - `crates/runtime/src/usage/mod.rs:98`, `:118-151`, `:238`, `:412`, `:694` (`UsageEngine`, bounded backfill `UsageWorker`, `signed_in_route_verified: false` default gate)
  - `crates/runtime/src/lib.rs` (exports `pub mod usage`)
- Storage schemas and roundtrips:
  - `crates/storage/src/schema/retained-v3.sql`, `crates/storage/src/schema/cache-v2.sql`
  - `crates/storage/src/lib.rs:12-13`, `:120-230` (`RETAINED_SCHEMA_VERSION = 3`, `CACHE_SCHEMA_VERSION = 2`, `UsagePreferences`, `RelayConsent`, `RelayProfileRecord`, `QuotaAlertWatermark`, `UsageRetainedState`, `UsageAggregateRow`, `QuotaSnapshotRow`, `Write`)
  - `crates/storage/src/database.rs:129`, `:141`, `:149`, `:437`, `:450`, `:849` (`usage_retained`, `usage_aggregates`, `quota_snapshots`, migrations, `usage_retained_and_cache_roundtrip`)
  - `crates/storage/src/writer.rs:142-154` (`try_usage_retained`, `try_usage_aggregates`, `try_quota_snapshots`)
- Desktop Usage feature, inspection routing, and CLI relay mode:
  - `apps/desktop/src/features/usage/mod.rs:29`, `:86-155`, `:744` (`start_worker`, `stop_worker`, `view`, `daily_chart_section` + accessible table, filters, context warnings, 5h/7d gauges, opt-in alerts with exact `Open usage` scope link, Refresh & relay controls, Private display masking)
  - `apps/desktop/src/features/inspection/mod.rs:27` (`Page::Usage => usage::view(state, cx, t)` via `#[path = "../usage/mod.rs"] mod usage;`)
  - `apps/desktop/src/main.rs:151` (`--claude-relay` handler `run_claude_relay` and usage worker lifecycle in `run_observation`)

## Verification runs

All outputs captured in [checks.txt](./checks.txt):

- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` -> exit 0 (dependency direction check, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings`, `cargo build --workspace --offline --locked`)
- `cargo test --workspace --offline` -> exit 0 (`agent_lens_runtime`: 3 passed; `agent_lens_storage`: 1 passed)
- `cargo run --offline --locked -p agent-lens-runtime --features dev-fixtures --example r1d-verify` -> exit 0 (5 `PASS` lines covering ledger/backfill, quota alerts, refresh worker/decoders, and status-line relay)
- `cargo build --offline --locked -p agent-lens --features dev-fixtures --example r1d-desktop-verify` -> exit 0
- `powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1d/verify-headless.ps1` -> exit 0 (10 `PASS` lines across `usage-initial`, `usage-table`, `usage-alert-scope`, `usage-private`, plus wide/narrow `light`, `dark`, `dark-hc` layouts)
- Regression checks: `r0c-verify` -> exit 0; `r1a-verify` -> exit 0; `r1b-verify` -> exit 0

## Design choices for ambiguities within R1D scope

- Preserved `crates/storage::Preferences`, `RetainedState`, and `CacheSnapshot` struct shapes unchanged and added separate `UsagePreferences`, `UsageRetainedState`, `UsageAggregateRow`, and `QuotaSnapshotRow` tables/APIs (`retained-v3.sql`, `cache-v2.sql`) so R0C verification (`apps/desktop/examples/r0c-verify.rs`) compiles and passes untouched.
- Declared `#[path = "../usage/mod.rs"] pub(crate) mod usage;` inside `apps/desktop/src/features/inspection/mod.rs` instead of `main.rs` alone so `apps/desktop/examples/r1c-verify.rs` (which includes `features/{inspection,projects,transcript}` directly) continues to build without modifying `r1c-verify.rs` or `features/transcript`.
- Named the desktop UI example `r1d-desktop-verify` (`apps/desktop/examples/r1d-desktop-verify.rs`) instead of reusing `r1d-verify` because `crates/runtime/examples/r1d-verify.rs` shares `target/debug/examples/` in the Cargo workspace.
- Kept the global shell status bar in protected `features/transcript/shell.rs` untouched; in-page Usage notifications (`apps/desktop/src/features/usage/mod.rs`) provide the `Open usage` action linking to the exact `QuotaScope`.

## Needs the user or Claude

The offline R1D runtime and UI suites cannot execute live `claude` CLI commands per policy. Once an operator verifies the signed-in Windows route against a disposable `CLAUDE_CONFIG_DIR` (and temporary profile for the relay), pass output can be recorded and item 4 / item 5 checked off:

1. **Live Claude `/usage` refresh probe against a disposable signed-in home** (neutral CWD, explicit `--claude-home` & native `claude.exe` path; checks `num_turns == Some(0)` and non-empty quota samples):
   ```powershell
   $env:Path = "C:\Users\PC\.cargo\bin;$env:Path"
   cargo run --offline --locked -p agent-lens-runtime --features dev-fixtures --example r1d-verify -- --verify-live-refresh "<DISPOSABLE_CLAUDE_HOME>" "<PATH_TO_CLAUDE_EXE>"
   ```
   Expected pass output:
   ```text
   PASS live Claude /usage refresh: <redacted window summary>
   ```
   After this passes on the target signed-in Windows build, set `signed_in_route_verified` to `true` in `crates/runtime/src/usage/mod.rs:143` (or wire an explicit runtime verification flag).

2. **Live temporary-profile Claude status-line relay install & removal check** in an isolated temp folder:
   ```powershell
   $env:Path = "C:\Users\PC\.cargo\bin;$env:Path"
   cargo run --offline --locked -p agent-lens-runtime --features dev-fixtures --example r1d-verify -- --verify-live-relay "<DISPOSABLE_TEMP_DIR>"
   ```
   Expected pass output:
   ```text
   PASS live temporary relay install and removal
   ```
