# R1 implementation — Observe Claude Code and Codex

[← R0](r0-implementation.md) · [Plan index](../README.md) · [R2 →](r2-implementation.md)

R1 ports the extension's M1 observation workflows to desktop. It depends on R0's selected shell and local runtime boundaries. The external histories remain readable while later phases add execution controls.

## R1A

**Source discovery and ingestion.** Own the runtime source scheduler and both observation adapters.

- [ ] Resolve default user homes, configured profile homes, and observation-only roots. Validate canonical local paths and approved file classes before any read. Preserve scope across aliases, stale indexes, and disappearing roots.
- [ ] Enumerate Claude main/child JSONL, task metadata and presence evidence and Codex current/legacy rollouts, advisory index and writer markers. If archive discovery is approved, qualify the Codex `archived_sessions` path as a separate observation source. Record version/coverage and identify external work from verified evidence. Build a recent-first catalog with lazy historical payload loading.
- [ ] Pair scoped watch hints with polling. Coalesce bursts, reconcile old-folder resumes, midnight rollover, inaccessible/replaced metadata and missed events. Track bytes and file generation. Reassemble complete UTF-8 lines, strip CRLF/BOM, bound records, and invalidate derived data on truncate or rewrite.
- [ ] Decode provider records to the shared envelope. Capture exact launcher startup evidence and app-visible lifecycle fields, drop private classes, and apply redaction before projections leave the runtime. Keep bounded diagnostics for unknown and malformed records.

**Verify.** Replay existing sanitized [Claude](../02-claude-code-data.md) and [Codex](../03-codex-data.md) fixture shapes through a disposable source root. Append an incomplete Unicode line in pieces and recreate a rollout at the same path. Simulate a lost watch event and a denied directory. Confirm one catalog entry per session, byte accuracy, expected recovery, and no reads outside the approved source.

**Codex work order.**
- Branch and worktree: `r1/phase-a` · `../agent-lens-wt-r1a`
- Depends on: R0 (shell, runtime boundaries, fixture mode)
- Owns: the runtime source scheduler and both observation adapters (Claude, Codex); must not edit: `features/*`, `crates/ui`
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git only (live source checks use disposable roots from fixtures)
- User gate: none
- Effort: high â€” multi-crate runtime, file watching, parsing and redaction
- Done when: every checklist box is checked with file:line in `docs/evidence/r1a/README.md`, checks pass, and the Verify steps are recorded.

## R1B

**Session model, ancestry, and file evidence.** Own the common reducers and lookup actions using R1A's validated source envelopes and generation events.

- [ ] Derive canonical project, session, lane, turn, and row IDs. Preserve Claude prompt branches, native call/result links, Codex item/turn order, late results, and bounded output references. Keep unmatched and conflicting evidence explicit.
- [ ] Resolve Claude subagents, Codex descendants and Claude-to-Codex delegation from exact structured evidence or the launcher marker `AGENT_LENS_CODEX_SESSION=<UUID>`. Verify cwd, launch interval, and exact resumed turn. Reject cycles, stale candidates, and broad searches across temporary roots.
- [ ] Index read/edit provenance, association to agent and tool call, represented vs applied changes, and historical diff completeness. Provide verified Open file and Open recorded diff actions. Limit current file reads to approved paths and keep the recorded patch tied to old evidence after the file changes.

**Verify.** Replay exact, late, and conflicting child relationships and mixed Claude/Codex file activity. Use the authorized disposable Git Bash launcher example from [delegation](../05-subagents-and-files.md) to verify exact startup attribution when practical. Inspect one nested Codex run, current-file Open, and historical diff. Alter the working file and ensure the recorded patch and attribution stay intact.

**Codex work order.**
- Branch and worktree: `r1/phase-b` · `../agent-lens-wt-r1b`
- Depends on: R1A
- Owns: the common reducers and lookup actions in the runtime; must not edit: the R1A source adapters, `features/*`, `crates/ui`
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: the authorized disposable Git Bash launcher example (if practical); git
- User gate: none
- Effort: high â€” ancestry, delegation matching and file provenance logic
- Done when: every checklist box is checked with file:line in `docs/evidence/r1b/README.md`, checks pass, and the Verify steps are recorded.

## R1U

**UI design direction and component kit.** Own the visual tokens and shared components in `crates/ui`, the design gallery fixture, and `docs/design/`. R1U needs only the R0 shell and fixture mode, so it can run alongside R1A and R1B. R1C does not start until the user approves R1U.

Agent Lens follows the interaction patterns of popular open-source agentic editors and agent GUIs. It does not copy their code, branding, logos, icons or other assets. Star counts below were taken from GitHub on 2026-11-29.

| Reference | Stars | Stack | What to study |
| --- | --- | --- | --- |
| [anomalyco/opencode](https://github.com/anomalyco/opencode) | 229.9k | TypeScript | Session layout, folded tool calls, session list, model and agent pickers. Its Rust port [opencode-rune](https://github.com/anomalyco/opencode-rune) (1.2k) is the rendering reference in `personal/_reference/` |
| [openai/codex](https://github.com/openai/codex) | 136.7k | Rust TUI | Transcript density, exec and patch rows, status line, approval prompts |
| [zed-industries/zed](https://github.com/zed-industries/zed) | 95.9k | Rust (GPUI) | Agent panel and thread view, inline diff review, native keyboard flow. Closest stack match |
| [OpenHands/OpenHands](https://github.com/OpenHands/OpenHands) | 94.5k | TypeScript | Conversation and workspace panes, action and observation rows |
| [pingdotgg/t3code](https://github.com/pingdotgg/t3code) | 83.1k | TypeScript | One GUI for Claude Code and Codex, multi-session list, chat for both agents |
| [cline/cline](https://github.com/cline/cline) | 72.0k | TypeScript | Approval cards, plan and act modes, checkpoints, context and token bar |
| [aaif-goose/goose](https://github.com/aaif-goose/goose) | 57.1k | Rust + TypeScript | Desktop chat app, session history, settings and provider screens |
| [BloopAI/vibe-kanban](https://github.com/BloopAI/vibe-kanban) | 28.9k | Rust + TypeScript | Overview of many agent runs, per-run diffs and status (Agent map, Background tasks) |
| [Kilo-Org/kilocode](https://github.com/Kilo-Org/kilocode) | 28.2k | TypeScript | Mode and model selection, task history |
| [winfunc/opcode](https://github.com/winfunc/opcode) | 22.5k | TypeScript (Tauri) | Claude Code GUI: projects and sessions browser, usage dashboard |

Roo Code and Void are archived and Aider and Gemini CLI are terminal-only, so they are not primary references.

- [ ] Study each reference from its public README, docs, screenshots and official release builds. Write `docs/design/references.md`: one section per Agent Lens surface (transcript, tool and agent rows, diffs, composer and `/` menu, status line, sidebar, Agent map, approvals, Usage). For each one, record which reference patterns to adopt, which to reject and why. Cite the source and license of each image or note. Keep screenshots out of the repo unless the license allows them.
- [ ] Write `docs/design/direction.md` with two candidate visual directions. Each covers density, layout grid, type scale, colour approach, corner radius, elevation and motion. Both stay Claude Code-style chat-first per [Desktop UI](../08-ui.md).
- [ ] Implement the tokens in `crates/ui`: colour for light, dark and high contrast; spacing and type scales; UI and monospace fonts; radius; elevation; motion durations with reduced-motion; tool, diff, warning and agent-state colours; focus ring.
- [ ] Implement the shared components: app frame (sidebar, tabs, header with Views), transcript rows (user, assistant Markdown, folded tool call, agent or subagent row, code block, diff block), inline card, composer with `/` menu, status line, overlay and popover, list row, button, badge and state chip, and empty, loading, error and unavailable states.
- [ ] Add a `design-gallery` fixture that shows every component in every theme. Add static mock screens on synthetic data: Chat with tool and agent rows, All projects sidebar, Agent map, and the Usage card. No live data or runtime wiring.

**Verify.** Render the gallery and the four mock screens in light, dark and high contrast, at full width and at the narrow drawer width, on Windows 11. Save PNGs and `--tree` output in `docs/evidence/r1u/`. Check text contrast at 4.5:1 or higher, a visible focus ring, keyboard order and reduced motion. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.

**User approval gate.** Show the user both directions as rendered PNGs. The user picks one, and Agent Lens records the choice in [Open decisions](../open-decisions.md). Rework the chosen direction until the user approves the four mock screens. R1C starts only after that approval.

**Codex work order.**
- Branch and worktree: `r1/phase-u` · `../agent-lens-wt-r1u`
- Depends on: R0 (shell and fixture mode); can run alongside R1A and R1B
- Owns: `crates/ui` tokens and components, the design gallery fixture, `docs/design/`; must not edit: the runtime crates, `features/*` wiring
- Prefetch: fonts or UI crates only if the plan names them; otherwise none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: reading public reference READMEs, docs and release builds; Windows 11 PNG capture if the sandbox cannot render; git
- User gate: user approves R1U before R1C starts
- Effort: medium â€” UI and docs, no runtime logic
- Done when: every checklist box is checked with file:line in `docs/evidence/r1u/README.md`, checks pass, and the Verify steps are recorded.

## R1C

**Desktop observation surfaces.** Own `features/projects`, `features/transcript`, and the observation portions of `features/inspection` using R1B's read models and the approved R1U tokens and components. Build every surface from the R1U component kit. Do not add one-off styles.

- [ ] Open All projects with Live, Today, and Earlier rows, paginated historical loading, nested child lanes, source coverage, profile filtering, and exact session links. Provide a concrete unavailable reason when a row's source cannot be materialized.
- [ ] Add Timeline, Files, Agent map, Usage entry point, observed Background tasks, and a native status summary. Use shared projections for views, stable row/list keys, bounded detail pages, keyboard reachability, and explicit latest-follow/Jump to latest behavior.
- [ ] Show ordered calls, eligible expanded content and agent detail in native overlays. Provide Open transcript, file and recorded diff opening, and read-only Stop agent until the exact scope has a verified control. Apply private-display projection to every surface, including notices and copied content.
- [ ] Share theme, focus, high-contrast, and narrow-window behavior through the desktop shell and the R1U component kit.

**Verify.** Use headless `--tree` and `--script` to page Earlier, open a child transcript, expand evidence, and restore focus. Check native file and diff actions, theme, narrow layout, and screen-reader navigation on Windows. Profile warm catalog startup, active append latency, paging and scroll under the [architecture budgets](../07-architecture.md#parsing-merging-and-resource-budgets). Record timings for large replays and busy watchers.

**Codex work order.**
- Branch and worktree: `r1/phase-c` · `../agent-lens-wt-r1c`
- Depends on: R1B and R1U (approved by the user)
- Owns: `features/projects`, `features/transcript`, the observation part of `features/inspection`; must not edit: `crates/ui` tokens (use the R1U kit), runtime reducers
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: Windows native file/diff open and screen-reader checks; startup profiling on a real catalog; git
- User gate: none
- Effort: high â€” large multi-surface UI over shared projections
- Done when: every checklist box is checked with file:line in `docs/evidence/r1c/README.md`, checks pass, and the Verify steps are recorded.

## R1D

**Usage, context, and limits.** Own the ledger, quota workers, and `features/usage` using R1B's scopes and R1C's view entrypoint.

- [ ] Count provider-reported token categories using the source-specific rules. Deduplicate repeated responses, copied records, parent/child evidence, Codex cumulative vs per-turn observations, and replays after generation change. Backfill bounded historical aggregates by date, project, profile, provider, model, and lane as applicable.
- [ ] Present daily and scoped totals, an accessible chart and data table, model/effort provenance, context fill and capacity, and 5-hour/weekly limits with reset, provenance, age and unavailable states. Treat windows independently and keep tokens, context, and percentages as the displayed units.
- [ ] Add opt-in quota notifications for eligible active profiles using the thresholds and deduplication rules in the [limits design](../06-usage-and-limits.md#account-quotas-and-status-line-relay). Link each notification to its exact Usage scope.
- [ ] Port Claude local Refresh limits to its own worker using `claude -p "/usage"` passed by argv to the verified native executable. The Phase E Windows probe on 2.1.330 observed zero model turns and decoded `usage_report.rate_limits.limits` for both windows. Prefer the verified structured shape and retain the recorded text fallback. Reverify the installed Rust app's signed-in route before enabling it. Gate scheduling and explicit refresh on a configured home and eligible CLI and keep a failed refresh from displacing a prior eligible sample. [Historical probe results](../cli-evidence.md)
- [ ] Offer the consented Claude status-line relay as a fallback using allowlisted snapshot data, atomic writes, chaining, and reversible install. Preserve prior provider settings and behavior, detect concurrent edits or precedence conflicts, and remember declined consent. Keep quota samples scoped to the verified account/profile, provider bucket and window.

**Verify.** Match both providers' token totals, date rolls, skipped unknowns, and quota windows to hand counts in a replay. Verify one opt-in quota alert for a jump across both thresholds, suppression for stale data and a new eligible alert after reset. In an authorized signed-in disposable Claude home compare the official `/usage` windows and reset times, confirm absence of a model turn, record the actual output frame, and exercise a failed refresh with a prior sample. Install, chain, and remove the fallback against a temporary profile. Confirm the existing status output and settings are restored and two homes stay separate. [Counting and quota rules](../06-usage-and-limits.md)

**Codex work order.**
- Branch and worktree: `r1/phase-d` · `../agent-lens-wt-r1d`
- Depends on: R1B and R1C
- Owns: the usage ledger, quota workers, `features/usage`; must not edit: `features/projects`, `features/transcript`, R1B reducers
- Prefetch: a chart crate only if the plan needs one; otherwise none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: live `claude -p "/usage"` in a signed-in disposable Claude home; status-line relay install/chain/remove on a temporary profile; git
- User gate: none
- Effort: high â€” accounts, quota data and CLI transport
- Split: step 1 ledger and token counting plus the Usage view (items 1â€“2), step 2 quota alerts, Refresh limits worker and status-line relay (items 3â€“5)
- Done when: every checklist box is checked with file:line in `docs/evidence/r1d/README.md`, checks pass, and the Verify steps are recorded.

## R1E

**Signals, parent navigation, and read-only profiles.** Own the shared projections and actions in the shell after R1B–D provide the evidence, navigation, and ledger.

- [ ] Derive Possible loop per lane, the three Done without checks outcomes for completed root turn trees, and High/Critical context levels. Preserve polling and confirmed edit/check distinctions, reset on compaction, expose configurable thresholds/ignore settings, and keep optional context alerts off by default.
- [ ] Project warning labels, grouped repeated rows, evidence links, Signals and Has warnings filters, and generation-safe counts for Stats. Provide exact Open parent from session header, Timeline lane header, Agent map and sidebar with a multi-launch chooser, highlight/focus, and Back.
- [ ] Add local profile settings, active and unassigned scope, saved-home metadata, read-only Accounts state, last check and Unknown reason. Offer user-initiated official status in a scoped terminal. Keep verified-probe enablement in [R2J](r2-implementation.md#r2j).
- [ ] Keep observed model and effort tied to their evidence source, with a missing state when unrecorded. Include stable profile labels on session rows, usage and model views, and Agent map.

**Verify.** Use mixed parent/child and profile fixtures to verify loop threshold and reset, changed polling output, each checks outcome, ignored docs edits, context threshold/compaction, and one alert per applicable epoch. Verify parent navigation for each lane relation and multiple launches, and verify Back restores the precise row and filters. Inspect a simulated signed-out status, an unverified Unknown state, and an unassigned session scope. [Run signals](../04-session-model.md#run-signals)

**Handoff.** Record timings, offline replay evidence, any authorized disposable CLI checks, and remaining coverage with reasons. R2 consumes the catalog, projections, ledger, and profile IDs.

**Codex work order.**
- Branch and worktree: `r1/phase-e` · `../agent-lens-wt-r1e`
- Depends on: R1B, R1C and R1D
- Owns: the shared projections and actions in the shell (signals, parent navigation, profile settings); must not edit: the R1D ledger, R1A/R1B adapters
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: a scoped terminal official-status check; signed-out and Unknown state checks with real homes; git
- User gate: none
- Effort: medium â€” projections over existing evidence, small UI
- Done when: every checklist box is checked with file:line in `docs/evidence/r1e/README.md`, checks pass, and the Verify steps are recorded.
