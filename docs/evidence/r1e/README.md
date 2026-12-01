# R1E evidence

- Branch: `r1/phase-e`
- Worktree: `../agent-lens-wt-r1e`
- Base: `64fe980` (R1C and R1D merged). The `75dca55` CI fix for the R1D test is on main for Claude's integration.
- Scope: Run signals and counts, exact parent navigation, local profile settings and read-only Accounts, plus observed model and effort provenance in the desktop shell.

## Phase checklist

1. [x] Derive Possible loop per lane, the three Done without checks outcomes for completed root turn trees, and High/Critical context levels. Preserve polling and confirmed edit/check distinctions, reset on compaction, expose configurable thresholds/ignore settings, and keep optional context alerts off by default.
2. [x] Project warning labels, grouped repeated rows, evidence links, Signals and Has warnings filters, and generation-safe counts for Stats. Provide exact Open parent from session header, Timeline lane header, Agent map and sidebar with a multi-launch chooser, highlight/focus, and Back.
3. [x] Add local profile settings, active and unassigned scope, saved-home metadata, read-only Accounts state, last check and Unknown reason. Offer user-initiated official status in a scoped terminal. Keep verified-probe enablement in R2J.
4. [x] Keep observed model and effort tied to their evidence source, with a missing state when unrecorded. Include stable profile labels on session rows, usage and model views, and Agent map.

## Implementation and replay

| Item | Implementation and evidence |
| --- | --- |
| 1 | The signal projection uses paired tool calls, confirmed edits and recorded check outcomes across verified root-turn trees. It tracks context pressure through compaction, with opt-in, per-scope alert watermarks. The runtime example exercises the loop threshold, changed polling output, all three checks outcomes, ignored docs edits, cross-lane checks and alerts across epochs. [Loop derivation](../../../crates/runtime/src/signals.rs#L773) · [Checks](../../../crates/runtime/src/signals.rs#L1095) · [Context](../../../crates/runtime/src/signals.rs#L1465) · [Signal settings](../../../apps/desktop/src/features/inspection/accounts.rs#L314) |
| 2 | The desktop replay expands a repeated-call group and checks both filters, the evidence controls, exact spawning-row focus from all four entry points, newest-first launch choices and Back restoration. The runtime replay replaces source generations and verifies stable counts. [Timeline rows](../../../apps/desktop/src/features/transcript/rows.rs#L629) · [Generation-aware counts](../../../crates/runtime/src/signals.rs#L453) · [Parent action and Back](../../../apps/desktop/src/features/transcript/shell.rs#L598) · [Desktop replay](verify-headless.ps1) |
| 3 | The storage transaction saves the observation-approved home, profile metadata and initial selection together. The fixture projects simulated Signed out, Unknown with a reason, the last checked time, active profiles and Unassigned. The runtime verifies the terminal launch specification against a disposable home and executable stub. [Profile registry](../../../crates/runtime/src/profiles.rs#L95) · [Registration transaction](../../../crates/storage/src/database.rs#L654) · [Accounts](../../../apps/desktop/src/features/inspection/accounts.rs#L27) · [Terminal launch](../../../crates/runtime/src/profiles.rs#L617) |
| 4 | Model and effort each retain an evidence row and source label. Missing fields remain visible as unrecorded. Session rows and Usage use stable saved-profile labels, which the replay also checks in Agent map detail. [Model and effort derivation](../../../crates/runtime/src/signals.rs#L1615) · [Agent map](../../../apps/desktop/src/features/inspection/agents.rs#L468) · [Usage models](../../../apps/desktop/src/features/usage/mod.rs#L946) |

## Regular executable captures

The capture harness builds on a synthetic two-provider catalog and isolated retained storage. It uses the regular `agent-lens.exe --r1c-launch <disposable> --size 1440x900 --theme dark --snap docs/evidence/r1e/app-dark.png` entry point, plus scripted view selection. Every launch joins the observation worker, runtime and storage before exit. [Capture harness](capture.ps1) · [Command output and timings](checks.txt)

| Surface | Difference from the R1U capture |
| --- | --- |
| [Chat and sidebar](app-dark.png) | The rail and rounded reading pane use the R1U canvas, spacing, and tokens. The observation shell has a title bar with Privacy and Views controls, project and date groups, filters, source coverage, and a status footer. The R1U reference has session tabs, provider icon rows, active indicators, and a composer. The later shell alignment belongs to R1F. [R1U Chat](../r1u/rune-chat-dark-wide.png) · [R1U Projects](../r1u/rune-projects-dark-wide.png) |
| [Timeline](timeline-signals-dark.png) and [launch chooser](parent-chooser-dark.png) | Timeline uses the Chat reading measure with timestamped evidence, collapsible repeat groups and a check marker. The chooser uses the R1U raised popover, anchored at Open parent, with lane, launch time and role. R1U has no dedicated Timeline or parent-chooser capture. [R1U Chat](../r1u/rune-chat-dark-wide.png) |
| [Agent map](agent-map-dark.png) and [agent detail](agent-detail-dark.png) | The map is an inspection pane with nested lanes, and its details use the kit overlay. R1U shows its sample map inside a compact toolbar popover. R1E adds profile, evidence provenance, context pressure and exact parent navigation. [R1U Agent map](../r1u/rune-agents-dark-wide.png) |
| [Accounts](accounts-dark.png), [light](accounts-light.png) and [narrow](accounts-narrow-dark.png) | Accounts uses the raised inspection cards, labeled badges, and responsive drawer from the shared composition. It adds provider groups, home metadata, last check, Unassigned and the status action. R1U has no Accounts screen. [R1U Usage](../r1u/rune-usage-dark-wide.png) · [R1U narrow Usage](../r1u/rune-usage-dark-narrow.png) |
| [Settings](settings-dark.png) and [statistics](settings-stats-dark.png) | Settings sits in the same reading pane and adds form controls and a summary of generation-safe counts. R1U has no Settings or Stats capture. [R1U Usage](../r1u/rune-usage-dark-wide.png) |
| [Usage](usage-dark.png) and [models](usage-models-dark.png) | The R1U fixture shows a single conversation with fixtures for context and quotas. The regular app shows provider and profile totals, filters, historical rows, a model/effort breakdown and explicit unavailability. [R1U Usage](../r1u/rune-usage-dark-wide.png) |

## Verification and handoff

- The Rust gate, five workspace tests, seven runtime replay checks, desktop key discovery, fourteen headless assertions and twelve regular-executable captures all passed. Fixture roots use the shared Cargo target because the Windows observer could not read sessions under the ambient temp path in this sandbox. [Rust gate](checks.txt#L4) · [Workspace tests](checks.txt#L20) · [Runtime replay](checks.txt#L86) · [Desktop example](checks.txt#L108) · [Headless replay](checks.txt#L199)
- The regular-executable Chat and Timeline captures took 2.55 and 2.78 seconds including startup, scripted input and capture. The linked-parent Back replay took 3.56 seconds including its full script. Timeline capture frame CPU p95 was 18.52 ms, with 8 of 120 frames above the 16.67 ms budget after the first frame. These timings are from the sandbox debug build. [Capture timings](checks.txt#L123) · [Back replay](checks.txt#L219)
- A matching loop can span a compaction when lane and key agree, as allowed by the signal specification. Context pressure clears on compaction until another eligible sample arrives. Repetition uses the normalized fields supplied by R1A and R1B. Claude Read ranges and some search selectors are absent from those fields, so R1E has limited visibility into those argument changes. Unscoped Codex settings use Recorded provenance when the normalized row cannot identify a turn.
- Newly saved observation homes enter the catalog at the next launch. R2 consumes approved catalog scopes, `Snapshot` and `Ancestry`, the R1E projections and exact row targets, the existing R1D `UsageProjection`, and retained `ProfileRegistry` IDs. [Launch wiring](../../../apps/desktop/src/main.rs#L73) · [Projections](../../../crates/runtime/src/signals.rs#L711) · [Profile registry](../../../crates/runtime/src/profiles.rs#L95)

## NEED_FETCH

None. The required dependencies resolved offline.

## Needs the user or Claude

Use the installed official native executables in a local Windows session. Replace the example paths below. Each invocation creates a separate disposable profile home and neutral working directory, then opens a visible terminal. The harness uses `claude auth status --json` or `codex login status` and leaves its output in that terminal.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1e/verify-official-status.ps1 -Provider claude -Executable 'C:\path\to\claude.exe'
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1e/verify-official-status.ps1 -Provider codex -Executable 'C:\path\to\codex.exe'
```

Report the provider build, whether the terminal used the selected disposable home, and the scrubbed signed-out or indeterminate result. The app's offline replay covers simulated Signed out and unverified Unknown. Live status behavior remains an operator check, and verified automatic probing belongs to R2J. Narrator review was waived. Claude owns branch integration and Windows CI.

## Open questions

None for R1E implementation. The live terminal and account observations above remain open.
