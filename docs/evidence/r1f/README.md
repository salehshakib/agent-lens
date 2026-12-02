# R1F evidence

Branch `r1/phase-f` at base `cb059e68635c3acd060d202e5c00b1607ee3a7c8`.

## Checklist

- [x] Replace the R1C shell layout with the R1U composition from `crates/ui/src/design/` (`chrome.rs`, `workspace.rs`, `composer.rs`): title bar with sidebar toggle, search, session tabs and New session; collapsible sidebar with Home, Search sessions, New session, a SESSIONS label and one-line rows (agent letter badge, truncated title, right-aligned status icon: spinner running, dot finished or unread, amber diamond needs attention); breadcrumb header (project / session) with token count and right-pane toggle; status bar (folder, agent, Local). Promote the pieces the real app needs from design-only fixture code into reusable kit components in `crates/ui`, and keep the design scenes rendering from the same components so preview and app cannot drift apart.
- [x] Feed every surface from the R1B/R1C projections: sidebar rows and tabs from the session catalog (Live, Today, Earlier grouping kept), the selected session's transcript in the R1U chat layout (user bubbles, Thought for / Used N tools rows, markdown, monospace code blocks), Files changed and Terminal in the right pane, and Agent map, Usage and All projects as R1U-styled views. Keep all R1C behavior (paging, filters, child links, unavailable reasons, private display, overlays, focus restore). The composer is shown in the R1U style but stays read-only with a clear "Chat arrives in R2" state until R2B wires sending.
- [x] First-run source approval: when no Claude Code or Codex source is approved, show a centered welcome card in the R1U style instead of an empty list. Detect the default homes (`%USERPROFILE%\.claude`, `%USERPROFILE%\.codex`, or `CLAUDE_CONFIG_DIR` / `CODEX_HOME` when set) through the R1A resolver, show each found home with its agent badge and session count estimate, and offer one primary action "Show my sessions" that approves the found homes, plus "Choose another folder" for custom homes and "Not now". Persist approvals in retained storage (R1E profile settings model when merged; otherwise the existing retained state) and start observation immediately without a restart. Never read credential or token files; approval covers history files only. Settings keeps a list of approved folders with Remove.
- [x] Visual gate: capture the regular executable (not a design scene) with an isolated storage dir and a sanitized fixture catalog via `--r1c-launch <dir> --snap`, at 1440x900 dark, light, high contrast and 420 px narrow, for: first run (welcome card), sidebar open and collapsed with sessions, a chat transcript, Files changed, Agent map and Usage. Put each next to the matching R1U capture in `docs/evidence/r1f/compare-*.png` and list every remaining visual difference with a reason. The phase is not done while the regular app and the R1U captures differ in layout, spacing, colors, typography or iconography without a recorded reason.

## Sidebar follow-up

- [x] Keep one Settings button in the footer. Its anchored popup offers Usage, Tasks, Accounts, Settings and Sources.
- [x] Show only top-level sessions in flat rows, grouped under Live, Today and Earlier.
- [x] Open the complete chat when a top-level session is selected.
- [x] Show child links at their spawning calls and open a read-only, drillable transcript modal with a breadcrumb, Back, Escape and Open as full session.
- [x] Preserve the clickable parent breadcrumb for children opened as full sessions and update the R1E and R1F replays.
- [x] Apply the archived M2 drill-down interaction using the R1U floating pane and transcript renderer.

The sidebar uses the existing catalog and hides a session once observation verifies its parent. During initial observation, a Codex run can appear provisionally until its launching transcript has been read. The title bar keeps its existing session tabs. Sources stays available from the popup without a separate footer warning. The modal shows the recorded child lane and only offers further drill-down where a spawning link is verified.

The regular executable passed the updated R1E and R1F replays. The R1F replay covers Settings keyboard navigation and dismissal, popup-to-Sources focus, the unified child modal, nested Escape and focus restoration, and opening a child as a full session. [Check output](checks.txt)

[Settings popup](settings-popup-dark.png) · [Child modal](child-modal-dark.png) · [Nested child modal](child-modal-nested-dark.png)

### Refactoring UI check

| Diagnostic | Result | Reason |
| --- | --- | --- |
| Blur test | Pass | A blurred dark capture still distinguishes the selected row, period groups, and footer. |
| Grayscale | Pass | The selected fill and marker, group captions, and breadcrumb hierarchy remain distinct in the grayscale review. |
| White space | Pass | The 16 px group gap and 24 px section gap distinguish groups from the 4 px row rhythm. |
| Labels vs values | Pass | Muted uppercase captions and the neutral Settings icon sit below regular-weight primary titles in the visual hierarchy. |
| Spacing scale | Pass | The list and modal use the shared 4, 8, 16, and 24 px spacing tokens, with the existing 38 px R1U row height and 28 px controls. |
| Text width | Pass | Session titles share one line with the badge and status, and overflow truncates with an ellipsis. |
| Contrast | Pass | Muted text meets 4.5:1 on wide canvas, narrow drawer, and elevated surface in all three themes. |
| Depth | Pass | Rows stay flat, selection uses one fill, and only the popup and modal use an elevated surface. |

Score **10/10** (8/8 × 10).

| Muted text contrast | Wide sidebar canvas | Narrow drawer panel | Elevated surface |
| --- | --- | --- | --- |
| Dark | 7.94:1 | 7.19:1 | 6.38:1 |
| Light | 5.78:1 | 6.09:1 | 5.53:1 |
| High contrast | 15.46:1 | 14.49:1 | 13.32:1 |

## Result by item

| Item | Result | Review and verification |
| --- | --- | --- |
| 1. Shared R1U shell | Done. Hydrogen’s shared components passed review. Codex fixed native title-bar insets, the Views popover anchor and focus return, and the narrow Files Changed entry. | The regular-executable replay verified session tabs and sidebar collapse, narrow drawer keyboard focus, and dedicated narrow Files navigation. [Shared chrome](../../../crates/ui/src/chrome.rs#L81) · [Shell composition](../../../apps/desktop/src/features/transcript/shell.rs#L1552) · [Checks](checks.txt) |
| 2. Observation views | Done with fixes. Codex applied profile and provider scope to tabs, reused sidebar filters and bounded Earlier paging in All projects, preserved file selection as actions update, and replaced raw tool diff rendering with scoped recorded actions. | R1C passed catalog paging, exact child navigation, inspection and privacy, focus return, and Timeline follow with the current Usage assertion. R1D and R1E replayed retained Usage and parent navigation. R1F verified exact tab switching, the read-only composer, Terminal, and both the approval-required and approved Files Changed states. [Catalog and tabs](../../../apps/desktop/src/features/projects/mod.rs#L58) · [All projects](../../../apps/desktop/src/features/projects/mod.rs#L291) · [Chat](../../../apps/desktop/src/features/transcript/rows.rs#L506) · [Workspace panes](../../../apps/desktop/src/features/inspection/workspace_view.rs#L206) · [Checks](checks.txt) |
| 3. First-run approval | Done with fixes. Codex included Codex archives in estimates, confined isolated default discovery to the fixture base, and made profile removal withdraw the old projection and cached details. Approvals receive fresh IDs. | Replay passed both detected homes, immediate observation, restart, Not now, a custom folder, retained Settings, and removal before and after restart. The native Browse dialog has a separate operator check below. [Welcome](../../../apps/desktop/src/features/inspection/onboarding.rs#L91) · [Resolver](../../../crates/runtime/src/profiles.rs#L819) · [Settings](../../../apps/desktop/src/features/inspection/accounts.rs#L315) · [Retained removal](../../../crates/storage/src/database.rs#L710) · [Observer root replacement](../../../apps/desktop/src/features/projects/observer.rs#L207) |
| 4. Visual gate | Done for fixture captures. Hydrogen handed verification off. Codex produced the regular app image and 35 comparisons. | The capture harness passed all 28 required variants and seven additional changed views. The comparison notes below record the differences. User visual acceptance is the separate merge gate. [Replay and capture harness](verify-headless.ps1#L63) · [Regular app](app-dark.png) · [Checks](checks.txt) |

## Implementation choices

- Not now dismisses first run for the current launch. Settings can reopen folder setup. If a batch approval succeeds for one folder, the app starts observing it and reports the other folder’s error.
- Folder removal drops history authority and cached desktop observations. An installed Claude status-line relay has its own consent and reversible configuration. Settings directs the user to uninstall an active relay from Usage before removing its folder.
- The R1F replay drives the regular executable with `--r1c-launch`, `--tree`, and `--script`. It seeds the existing R1E fixture catalog and supplies no credentials. Its explicit `--r1f-fixture-project` flag grants the verifier access to the canonical `repo` child of the isolated base. The default launch demonstrates the existing project-approval requirement for file evidence. [Fixture flag](../../../apps/desktop/src/main.rs#L51) · [Replay](verify-headless.ps1#L109)
- The native folder picker retains the Windows dialog and accepts Unicode paths. The launcher estimates session counts from allowlisted history directories and file names. The first-run controls persist approval before observation begins.

## Visual comparisons

The left side is the approved R1U capture or the equivalent R1U scene state. The right side is the regular executable with sanitized data. The welcome and custom form use the R1U chat shell as their reference because R1U has no onboarding scene. The Accounts, Settings and Timeline comparisons use their R1E views as references.

| Screen | Dark 1440 × 900 | Light 1440 × 900 | High contrast 1440 × 900 | Dark 420 × 760 |
| --- | --- | --- | --- | --- |
| Welcome | [PNG](compare-welcome-dark-wide.png) | [PNG](compare-welcome-light-wide.png) | [PNG](compare-welcome-high-contrast-wide.png) | [PNG](compare-welcome-dark-narrow.png) |
| Sidebar open | [PNG](compare-sidebar-open-dark-wide.png) | [PNG](compare-sidebar-open-light-wide.png) | [PNG](compare-sidebar-open-high-contrast-wide.png) | [PNG](compare-sidebar-open-dark-narrow.png) |
| Sidebar collapsed | [PNG](compare-sidebar-collapsed-dark-wide.png) | [PNG](compare-sidebar-collapsed-light-wide.png) | [PNG](compare-sidebar-collapsed-high-contrast-wide.png) | [PNG](compare-sidebar-collapsed-dark-narrow.png) |
| Chat | [PNG](compare-chat-dark-wide.png) | [PNG](compare-chat-light-wide.png) | [PNG](compare-chat-high-contrast-wide.png) | [PNG](compare-chat-dark-narrow.png) |
| Files Changed | [PNG](compare-files-changed-dark-wide.png) | [PNG](compare-files-changed-light-wide.png) | [PNG](compare-files-changed-high-contrast-wide.png) | [PNG](compare-files-changed-dark-narrow.png) |
| Agent map | [PNG](compare-agent-map-dark-wide.png) | [PNG](compare-agent-map-light-wide.png) | [PNG](compare-agent-map-high-contrast-wide.png) | [PNG](compare-agent-map-dark-narrow.png) |
| Usage | [PNG](compare-usage-dark-wide.png) | [PNG](compare-usage-light-wide.png) | [PNG](compare-usage-high-contrast-wide.png) | [PNG](compare-usage-dark-narrow.png) |

- **Shared shell and sidebar.** Both sides use the R1U 44 pt title bar, 242 pt wide sidebar, pane spacing, rounded surfaces, agent glyphs, and theme typography. R1F adds the Private display eye and the Usage action in the status bar. Actual catalog data changes tab counts, truncation, selection, badges and activity glyphs. R1F adds profile, provider and warning filters, Live/Today/Earlier captions, and a single Settings icon. The list shows top-level sessions and the transcript exposes linked child sessions. The narrow drawer keeps the same list and footer. Recorded paths are abbreviated in visible status and folder labels.
- **Chat.** The real run has a shorter prompt and reply, recorded tool groups and a failed check. R1U shows a scripted reasoning duration, a longer Markdown explanation and a Rust code block. Those different records change content height and whitespace. R1E context and check evidence adds a header row that wraps on narrow windows. Navigation focuses the session heading and draws the visible focus ring. The composer’s read-only label, observed model and disabled actions replace the design scene’s fictional editable prompt, mode and model.
- **Files Changed and Terminal.** Both use the R1U split-pane chrome, tab icons, file header and line treatment. R1F renders one recorded edit with a hunk header, recorded change counts and an evidence action. The reference has three files, longer context and complete source lines. Narrow R1F opens the file pane directly and focuses its tab. Terminal renders recorded commands and opens eligible output on demand, so the reference’s longer illustrative output and status content have different height and color. [Terminal comparison](compare-terminal-dark-wide.png)
- **Agent map.** The R1U scene shows a compact popover over chat. R1F retains the R1C navigable view on the shared pane and card, with room for recorded parentage, profiles, models, provenance and warning text. This moves the map to the reading column and replaces the fixture’s Close action with Back to chat. Its observed rows and evidence states change list height and status colors.
- **Usage.** The reference has one profile, three sample meters and a full-width Back action. R1F retains the R1D scope controls, both provider summaries, daily chart, available data table and model breakdown. Missing eligible quota samples show unavailable reasons. The Codex context warning uses its semantic color and text, and the provider summaries stack on narrow windows.
- **Welcome and custom folder.** A centered R1U card fills the empty main pane before approval. Source badges, estimates, the approval accent, alternative actions and path inputs occupy space that the reference uses for transcript, composer and status. The empty sidebar shows its session state. Source coverage is available from the Settings popup. [Custom folder comparison](compare-custom-folder-dark-wide.png)
- **All projects and search.** Both use the R1U card or popover width and shared session rows. One recorded project and a shorter result list leave more whitespace. Search has a filled entry field and opens before a session is selected in this replay. The All projects sidebar includes scope filters above the rows and the Settings icon below. [All projects comparison](compare-projects-dark-wide.png) · [Search comparison](compare-search-dark-wide.png)
- **R1E reference views.** The new chrome carries over Accounts and Timeline behavior and replaces the earlier wide text toolbar controls. Settings shows Approved folders and Sources above Signals, so fewer signal fields fit in its first viewport. Accounts abbreviates saved folder paths while retaining the scoped account actions. Timeline adds the R1U breadcrumb and status chrome around the same evidence and signal filters. The breadcrumb omits the old model and effort chips. The regular app shows observed model and effort in the Chat composer and keeps provenance in Agent map and Usage. [Settings](compare-settings-dark-wide.png) · [Accounts](compare-accounts-dark-wide.png) · [Timeline](compare-timeline-dark-wide.png)

## Verification

| Check | Result |
| --- | --- |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` | Exit 0. Dependency directions, formatting, all-target/all-feature Clippy, and locked offline workspace build. |
| `cargo test --workspace --offline -j 2` | Exit 0. All 10 tests passed. The sandbox required disposable `TEMP` and `TMP` under the shared Cargo target for history scanner fixtures. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1f/verify-headless.ps1 -Mode Replay` | Exit 0. Regular-executable fixture replay confirmed source approval, removal, navigation, focus, Files Changed and Terminal. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1f/verify-headless.ps1 -Mode Capture` | Exit 0. Previously captured 35 comparison sheets and `app-dark.png`. |
| R1C replay and regular retained launch | Exit 0 for both. The stock R1C headless script exited 1 on the Usage key and unavailable message superseded by merged R1D. The R1F compatibility replay exited 0 with that one assertion updated. [Compatibility script](verify-r1c-headless.ps1) |
| R1D runtime and desktop replay | Exit 0 for the runtime suite. The stock R1D desktop script exited 1 on the privacy label superseded by merged R1E. The compatibility replay exited 0 with the current label and the same assertion that the model name stays hidden. [Compatibility script](verify-r1d-headless.ps1) |
| R1E runtime and desktop replay | Exit 0 for both. Its runtime command-builder assertion requires inherited provider-home overrides cleared. The first run rejected the override and exited 1. |

Exact commands, exits, replay assertions, and timing output are in [checks.txt](checks.txt). These are sandbox debug timings. Some frames exceeded the 16.67 ms target, and the final replay recorded main-thread waits of 28 ms for detected-folder approval and 14 ms for removal. Native performance observations remain outside this replay.

## NEED_FETCH

None. The locked build and replays used cached dependencies.

## Needs the user or Claude

The interactive Windows Browse dialog remains for operator review. From the worktree root, run the following with the `dev-fixtures` executable built at `$env:CARGO_TARGET_DIR/debug/agent-lens.exe`. The harness opens two windows against disposable state. It uses the app and synthetic history only.

~~~powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1f/verify-native.ps1
~~~

Expected output after the reviewer completes the steps and confirms both windows behaved as described.

~~~text
PASS native Windows folder chooser, immediate observation, retained approval and removal
~~~

The phase plan assigns the real-home walkthrough and visual acceptance to the operator before merge. The fixture captures are available above. Narrator was waived.

## Open questions

None for implementation. Native Browse and visual acceptance are the remaining operator evidence.

