# R5 implementation — Gemini CLI and run statistics

[← R4](r4-implementation.md) · [Plan index](../README.md) · [Milestones](../15-milestones.md)

R5 verifies a third provider through the common adapter contract, then delivers local run statistics. Each phase has one owner. It depends on the R1 source and projection contracts and R2/R3 control/outcome evidence. Where a metric or control lacks provider evidence, show its coverage or unavailability.

## R5A

**Gemini CLI evidence.** Own versioned format and capability research once probing is authorized.

- [ ] Verify installed CLI versions and official home/session layout, including the Windows default and `GEMINI_CLI_HOME` override. Determine verified project bucket mapping and session ID sources on each targeted OS. Keep bucket names advisory.
- [ ] Capture sanitized session samples for new, resumed and modified history, including relevant tool/file evidence and token category scope. Document generation/rewrite behavior, attribution and runtime errors.
- [ ] Verify candidate official auth, headless/resume, model, limits and control interfaces independently. Record capability and profile-isolation evidence without accessing credential files. Keep each optional action unavailable until requirements are met.

**Verify.** Using disposable roots, capture a recorded Gemini conversation and one append or rewrite, compare the project/home/identity against the CLI result, and replay synthetic samples for unsupported record shapes. Record uncovered controls and any platform or version limitations. [Adapter contract](../07-architecture.md#adding-a-new-agent)

**Codex work order.**
- Branch and worktree: `r5/phase-a` · `../agent-lens-wt-r5a`
- Depends on: R1 source and projection contracts, R2 and R3 evidence
- Owns: Gemini CLI evidence harness, sanitized samples and the evidence write-up under `docs/evidence/r5a/`; must not edit: `crates/*` adapters
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: live Gemini CLI probing (home and session layout, headless/resume, auth, models, limits) on disposable roots without reading credential files; Codex builds the capture harness and synthetic samples
- User gate: user authorizes Gemini probing
- Effort: medium — research and evidence capture, no product code
- Done when: every checklist box is checked with file:line in `docs/evidence/r5a/README.md`, checks pass, and the Verify steps are recorded.

## R5B

**Gemini adapter and desktop surfaces.** Own `crates/adapter-gemini` and its registry entry after R5A verifies the local source scope and schema.

- [ ] Add adapter descriptor, version gate, scoped discovery, record translation, profile settings, and generation-safe observation with the shared platform/storage interfaces. Populate project, session, lanes, tools/files and supported tokens only from verified fields.
- [ ] Expose Gemini through All projects, Timeline, Files, Usage and native source settings. Retain familiar unavailable behavior for unverified capabilities. Connect approved optional controls through common actions after verification.
- [ ] Keep provider state and budgets independent and reuse the same watch/error/recovery path. Have disabling and re-enabling one provider rescan its own scope without taking others offline.

**Verify.** Open a replayed and an authorized disposable Windows Gemini session through the same native tree, inspect its defined file/tool and token evidence, and watch an append/rewrite. Disable/re-enable Gemini and confirm Claude/Codex observations remain correct. Repeat the supported OS checks as applicable.

**Codex work order.**
- Branch and worktree: `r5/phase-b` · `../agent-lens-wt-r5b`
- Depends on: R5A merged (verified source scope and schema)
- Owns: `crates/adapter-gemini` and its registry entry, plus the Gemini surfaces in All projects, Timeline, Files and Usage; must not edit: the Claude and Codex adapters
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: an authorized disposable Windows Gemini session for the live observation check; otherwise git only
- User gate: none
- Effort: high — new adapter, discovery and generation-safe observation
- Done when: every checklist box is checked with file:line in `docs/evidence/r5b/README.md`, checks pass, and the Verify steps are recorded.

## R5C

**Run statistics.** Own the bounded aggregates and Stats view after R5B establishes Gemini coverage and R3 has control outcomes.

- [ ] Backfill tool and command counts/failures, Possible loop streaks, Done without checks outcomes, context pressure crossings, and known interrupt/Stop outcomes. Keep rate denominators scoped to records with a known outcome, with explicit coverage and estimated/source-labeled data. Use stable scope and source generation to retire replaced contributions.
- [ ] Group/filter by day, project, profile, session, adapter, model and lane where recorded. Show accessible comparisons and tabular summaries with a pointer to exact source rows from each eligible drilldown.
- [ ] Use the same offline aggregates across all enabled adapters. Bound backfill throughput, storage and memory, let foreground activity take priority, and keep unknowns identifiable in the view.

**Verify.** Hand count mixed-provider fixture metrics, including unknown exits, compaction epochs and stop races. Compare results after append, replay, replacement and interrupted backfill. Follow each eligible statistic to its evidence and profile long-history backfill while scrolling an active conversation. [Run statistics UI](../08-ui.md#run-statistics-later)

**Codex work order.**
- Branch and worktree: `r5/phase-c` · `../agent-lens-wt-r5c`
- Depends on: R5B and R3 merged
- Owns: the bounded aggregates and the Stats view; must not edit: the provider adapters
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git only (fixtures and hand-counted metrics); the long-history backfill profiling run on a real machine
- User gate: none
- Effort: high — aggregates, backfill and bounded storage
- Done when: every checklist box is checked with file:line in `docs/evidence/r5c/README.md`, checks pass, and the Verify steps are recorded.
