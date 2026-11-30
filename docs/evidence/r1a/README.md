# Agent Lens R1A evidence

## Plan and checklist

1. **Done.** Resolve default user homes, configured profile homes, and observation-only roots. Validate canonical local paths and approved file classes before any read. Preserve scope across aliases, stale indexes, and disappearing roots. [Root configuration](../../../crates/runtime/src/observation/discovery.rs#L38) · [Root approval](../../../crates/runtime/src/observation/scheduler.rs#L1009) · [Windows handle validation](../../../crates/runtime/src/observation/local.rs#L215) · [Verification output](checks.txt#L73)
2. **Done.** Enumerate Claude main/child JSONL, task metadata and presence evidence and Codex current/legacy rollouts, advisory index and writer markers. If archive discovery is approved, qualify the Codex `archived_sessions` path as a separate observation source. Record version/coverage and identify external work from verified evidence. Build a recent-first catalog with lazy historical payload loading. [Claude discovery](../../../crates/runtime/src/observation/discovery.rs#L377) · [Task discovery](../../../crates/runtime/src/observation/discovery.rs#L450) · [Codex discovery](../../../crates/runtime/src/observation/discovery.rs#L508) · [Catalog](../../../crates/runtime/src/observation/scheduler.rs#L883) · [Verification output](checks.txt#L75)
3. **Done.** Pair scoped watch hints with polling. Coalesce bursts, reconcile old-folder resumes, midnight rollover, inaccessible/replaced metadata and missed events. Track bytes and file generation. Reassemble complete UTF-8 lines, strip CRLF/BOM, bound records, and invalidate derived data on truncate or rewrite. [Scheduler](../../../crates/runtime/src/observation/scheduler.rs#L449) · [Generation invalidation](../../../crates/runtime/src/observation/scheduler.rs#L143) · [Byte framing](../../../crates/runtime/src/observation/tail.rs#L131) · [Verification output](checks.txt#L78)
4. **Done.** Decode provider records to the shared envelope. Capture exact launcher startup evidence and app-visible lifecycle fields, drop private classes, and apply redaction before projections leave the runtime. Keep bounded diagnostics for unknown and malformed records. [Envelope](../../../crates/runtime/src/observation/mod.rs#L45) · [Claude decoder](../../../crates/runtime/src/observation/claude.rs#L12) · [Launcher evidence](../../../crates/runtime/src/observation/claude.rs#L727) · [Codex decoder](../../../crates/runtime/src/observation/codex.rs#L15) · [Projection redaction](../../../crates/runtime/src/observation/privacy.rs#L9) · [Verification output](checks.txt#L76)

## Implementation choices

- Both adapters and their shared envelope live in the existing runtime crate. The scheduler exposes a pull API for a background worker. Native hints coalesce for 100 ms, and independent discovery polls every 3 seconds while active or 10 seconds while idle. [Runtime API](../../../crates/runtime/src/observation/scheduler.rs#L395) · [Native watch](../../../crates/runtime/src/observation/scheduler.rs#L1291)
- Observation-only roots point directly to a history tree. Codex archives require a separate approval paired with a configured home. Claude task output requires an approved task root and a matching transcript Bash call and result. The scheduler reads a bounded startup prefix and emits the scoped evidence for later attribution. [Root constructors](../../../crates/runtime/src/observation/discovery.rs#L72) · [Task validation](../../../crates/runtime/src/observation/scheduler.rs#L863)
- Catalog metadata uses bounded first and last transcript windows and the last 4 MiB of the advisory Codex index. Detail pages carry byte cursors and generation IDs. A sampled overlap supplements file identity, length and modification time. An unterminated record remains pending until LF. [Catalog probes](../../../crates/runtime/src/observation/scheduler.rs#L1159) · [Overlap samples](../../../crates/runtime/src/observation/tail.rs#L33) · [Generation-aware read](../../../crates/runtime/src/observation/scheduler.rs#L713)

## Windows verification

The runtime example copied the existing sanitized Claude and Codex fixtures under `target/r1a-verify/` and exercised only disposable approved roots. It ran with Rust 1.99.1 on `x86_64-pc-windows-msvc`. [Fixture harness](../../../crates/runtime/examples/r1a-verify.rs#L32)

| Scenario | Observed result |
| --- | --- |
| Scope and catalog | Disposable default and override resolution and independent observation-only scope passed. A real junction and hard link were rejected. A restored profile retained its session key and acquired a new generation. The catalog contained three unique sessions in recency order and excluded stale advisory-only rows and the unapproved archive. [Output](checks.txt#L73) |
| Missed event and native hint | Polling discovered the new date folder and completed a split UTF-8 and CRLF line in an older folder at bytes 6347–6480. The native watch detected a new rollout in 126 ms. [Polling output](checks.txt#L78) · [Watch output](checks.txt#L86) |
| Replacement and record bounds | Same-path recreation invalidated the old generation and accepted BOM with an exact 194-byte cursor. A same-size rewrite, in-place truncate and child metadata replacement each invalidated prior evidence. The reader counted one oversized and one malformed record and resumed at byte 16777430. [Output](checks.txt#L79) |
| Denial recovery | A fixture-injected directory denial preserved unaffected sessions. Independent polling recovered the denied directory in 3001 ms after the denial was lifted. [Output](checks.txt#L84) |
| Decode and privacy | Main, child and presence records plus current and legacy rollouts retained byte ranges and lifecycle fields. Projections excluded private fixture sentinels. A scoped task emitted one exact launcher marker and ignored a stray UUID. [Output](checks.txt#L76) |

Verification covers Windows. The denial is a fixture injection. The launcher evidence is from sanitized source replay.

## Checks

- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` exited 0. Dependency directions, formatting, all-targets/all-features Clippy with warnings denied, and the locked offline workspace build passed. [Output](checks.txt#L1)
- `cargo test --workspace --offline` exited 0. The workspace reported zero unit and doc tests. [Output](checks.txt#L11)
- `cargo run --offline --locked -p agent-lens-runtime --features dev-fixtures --example r1a-verify` exited 0. All fixture assertions passed. [Output](checks.txt#L69)

## NEED_FETCH

None. All required Windows checks resolved from the offline cache.

## NEEDS_CLAUDE

None for R1A implementation and verification.
