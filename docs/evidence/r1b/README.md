# Agent Lens R1B evidence

## Plan and checklist

1. **Done.** Derive canonical project, session, lane, turn, and row IDs. Preserve Claude prompt branches, native call/result links, Codex item/turn order, late results, and bounded output references. Keep unmatched and conflicting evidence explicit. [Identity and generation](../../../crates/runtime/src/observation/session/reduce.rs#L38) · [Claude branches](../../../crates/runtime/src/observation/session/reduce.rs#L392) · [Codex turns and call pairing](../../../crates/runtime/src/observation/session/reduce.rs#L604) · [Output](checks.txt#L74) · [Invalidation](checks.txt#L77)
2. **Done in offline replay.** Resolve Claude subagents, Codex descendants and Claude-to-Codex delegation from exact structured evidence or the launcher marker `AGENT_LENS_CODEX_SESSION=<UUID>`. Verify cwd, launch interval, and exact resumed turn. Reject cycles, stale candidates, and broad searches across temporary roots. [Claude and Codex ancestry](../../../crates/runtime/src/observation/session/ancestry.rs#L100) · [Cycle rejection](../../../crates/runtime/src/observation/session/ancestry.rs#L464) · [Exact launch selection](../../../crates/runtime/src/observation/session/ancestry/delegation.rs#L205) · [Output](checks.txt#L75) · [Live launcher handoff](#needs_claude)
3. **Done.** Index read/edit provenance, association to agent and tool call, represented vs applied changes, and historical diff completeness. Provide verified Open file and Open recorded diff actions. Limit current file reads to approved paths and keep the recorded patch tied to old evidence after the file changes. [Provenance index](../../../crates/runtime/src/observation/session/files.rs#L336) · [Open file](../../../crates/runtime/src/observation/session/files.rs#L240) · [Open recorded diff](../../../crates/runtime/src/observation/session/files.rs#L289) · [Output](checks.txt#L76)

## Implementation choices

- The runtime derives session and lane identities from R1A scope and row identities from source generation, byte offset and ordinal. Late results update the tool run. An invalidated generation expires its result references and recorded file actions. Project grouping checks for a Git marker within the independently approved root and falls back to the recorded cwd. [Session reducer](../../../crates/runtime/src/observation/session/reduce.rs#L128) · [Project resolution](../../../crates/runtime/src/observation/session/paths.rs#L36)
- A task-file prefix from R1A carries a call ID and has no timestamp. Delegation needs a matching completion bound or timestamped inline evidence. Explicit recorded `CODEX_HOME` overrides remain unresolved because R1A omits the home pathname needed to verify them. The resolver uses the supplied envelopes from the approved observer. [Delegation resolution](../../../crates/runtime/src/observation/session/ancestry/delegation.rs#L205)
- File actions return a bounded UTF-8 preview and a read-only recorded diff model for R1C. Complete diffs require verified full add/delete sides. A unified patch retains verified hunk line numbers, and recorded excerpts remain partial. R1A omits Claude read-range metadata. [File lookup](../../../crates/runtime/src/observation/session/files.rs#L240) · [Diff completeness](../../../crates/runtime/src/observation/session/files/diff.rs#L57)

## Checks

All required checks exited `0` on Windows.

- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` passed formatting, workspace dependency directions, Clippy with warnings denied, and the locked offline workspace build. [Output](checks.txt#L1)
- `cargo test --workspace --offline` completed successfully. The workspace reported zero unit and doc tests. [Output](checks.txt#L11)
- `cargo run --offline --locked -p agent-lens-runtime --example r1b-verify` passed session reduction, ancestry, file actions, and generation invalidation. The example replays sanitized Claude and Codex data in disposable roots. It checks a nested Codex spawn and exact fresh and resume turns, then overwrites and removes the working file while the recorded patch and tool attribution remain available. [Fixture](../../../crates/runtime/examples/r1b-verify.rs#L229) · [Output](checks.txt#L70)

## NEED_FETCH

None. All required checks resolved from the offline cache.

## NEEDS_CLAUDE

The real Git Bash run requires the outside-sandbox handoff. Prepare an independently authenticated disposable Codex home at `target/r1b-live-profile`. From the worktree root, use a fresh PowerShell process and the verified native binary. If the binary is outside `PATH`, supply its full path to `-CodexExe`.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1b/verify-git-bash.ps1 -CodexExe (Get-Command codex.exe -CommandType Application -ErrorAction Stop).Source
```

A pass exits `0` and prints this line.

```text
PASS Git Bash launcher: real fresh and resumed Codex runs emitted exact markers; one rollout matched two distinct native turns
```

The launcher uses real Codex startup events and a real disposable rollout. The verifier supplies a synthetic Claude transcript to bind the Git Bash task files to the two calls and their timestamps. [Launcher](verify-git-bash.ps1#L1) · [Startup relay and verifier](../../../crates/runtime/examples/r1b-verify.rs)
