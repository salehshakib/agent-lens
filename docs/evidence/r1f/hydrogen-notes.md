# R1F Implementation Notes — Gemini 4 Hydrogen

Scope completed: **code changes only** for R1F (`Real app on the approved design, and first-run source approval`), leaving verification suite runs, fixture replays, screenshots, and evidence README authoring to Codex.

## Checklist Status & Code Map

### 1. Replace R1C shell layout with the R1U composition (44pt title bar, collapsible 242pt sidebar, breadcrumb header, status bar) and promote R1U primitives into `crates/ui`

- **Promoted `crates/ui` shared primitives (rendered identically by `crates/ui/src/design/` and `apps/desktop`)**:
  - `crates/ui/src/icons.rs:1-45` (and remaining icon definitions in `crates/ui/src/icons.rs`): extracted shared R1U SVG `Icon` glyphs (`SIDEBAR`, `SIDEBAR_OPEN`, `ATTENTION`, `LAYERS`, `HOME`, `FIND`, `NEW`, `PLUS`, `CLOSE`, `SPLIT`, `RING`, `FOLDER`, `MORE`, `EYE`, `EYE_OFF`, `CHANGES`, `TERMINAL`, `TREE`, `FILE`, `PREVIOUS`, `NEXT`, `SPLIT_DIFF`, `UNIFIED_DIFF`, `COMPOSE_PLUS`, `MIC`, `SEND`, `CHEVRON`, `CHEVRON_RIGHT`, `LENS`).
  - `crates/ui/src/components.rs:12-265`: added `AgentBrand` (`:12`), `SessionActivity` (`:28`), `ui_label` (`:61`), `separator` (`:69`), `scrim` (`:73`), `disclosure_motion` (`:80`), `reading_viewport` (`:91`), `agent_badge` (`:109`), `activity_icon` (`:127`), `disclosure_row` (`:141`), `usage_meter` (`:163`), `plain_control` (`:202`), `primary_button` (`:234`), and exported `icon_button` (`:252`) and `rust_spans` (`:557`).
  - `crates/ui/src/chrome.rs:11-242`: promoted `SessionItemProps` (`:11`), `session_item` (`:21`), `sidebar_toggle` (`:71`), `titlebar_frame` (`:81`), `sidebar_nav` (`:123`), `sidebar_section_heading` (`:143`), `session_header` (`:154`), `status_bar` (`:210`), and `drawer_container` (`:242`).
  - `crates/ui/src/workspace_pane.rs:10-193`: promoted `DiffCellKind` (`:10`), `DiffCell` (`:17`), `workspace_shell` (`:23`), `workspace_tab` (`:56`), `diff_stats` (`:86`), `file_header_bar` (`:94`), `diff_row` (`:128`), `diff_cell` (`:149`), and `terminal_line` (`:193`).
  - `crates/ui/src/composer_shell.rs:9-87`: promoted `composer_panel` (`:9`), `picker_chip` (`:21`), `send_button` (`:61`), and `read_only_composer` (`:87`, rendering `"Chat arrives in R2"`).
  - `crates/ui/src/lib.rs:3-13`: exported `chrome`, `components`, `composer_shell`, `icons`, `tokens`, `workspace_pane`.
- **Unified `crates/ui/src/design/` showcase onto the promoted components**:
  - `crates/ui/src/design/chrome.rs:4-15`, `:99`, `:239`, `:292`
  - `crates/ui/src/design/workspace.rs:5-11`, `:154`, `:169`, `:176`, `:249`, `:277`, `:322`, `:402`, `:541`
  - `crates/ui/src/design/composer.rs:4-6`, `:48`, `:152`
  - `crates/ui/src/design.rs:259`, `:390`, `:516`
- **Replaced the R1C desktop shell with R1U composition**:
  - `apps/desktop/src/features/transcript/shell.rs:1492`, `:1667` (`render_titlebar`: 44pt `titlebar_frame`, sidebar toggle, search button, session tabs, new-session icon button, private toggle, right-pane toggle, views menu trigger), `:1828` (`session_pane`: collapsible 242pt sidebar or drawer overlay on narrow viewports, breadcrumb `session_header` with `project / session`, token count, Back, Open parent, right-pane toggle, main transcript + `read_only_composer` or split right pane), `:2125` (`render_status_bar`: `folder`, `agent`, `Local` + usage pill/alerts).
  - `apps/desktop/src/features/projects/mod.rs:58` (`session_tabs`), `:122` (`sidebar`: `Home`, `Search sessions`, `New session`, `SESSIONS` section heading, one-line `session_item` rows with `C`/`X` badge, truncated title, right-aligned `activity_icon`, preserving `Live`/`Today`/`Earlier` buckets, search/filters, `Load older`, and footer navigation links).

### 2. Feed every surface from R1B/R1C projections and preserve all R1C/R1D/R1E interactions

- **Session catalog, tabs, and All projects view**:
  - `apps/desktop/src/features/projects/mod.rs:122` (`sidebar`), `:315` (`all_projects_page`), `:407` (`search_popover_body`).
  - `apps/desktop/src/features/projects/shared.rs:49-101` (`WorkspaceTab`, `Action` variants including R1F navigation, right-pane tabs/diff mode, approval actions, and `RemoveProfile`).
- **Chat transcript in R1U layout (`Thought for Xs` / `Used N tools`, inline diffs, checks)**:
  - `apps/desktop/src/features/transcript/rows.rs:413` (`view_row`), `:506` (`row_content` including user bubbles, markdown assistant blocks, monospace code blocks, and `Thought for Xs` disclosures), `:671` (`view_loop_group`), `:748` (`view_chat_tools_group` grouping consecutive tool calls into `"Used N tools"` disclosures with inline `diff_block`), `:791` (`inline_tool_diff`), `:834` (`view_turn_checks_marker`).
  - `apps/desktop/src/features/transcript/mod.rs:41` (`tool_group_anchor_for_row` for `reveal_pending` auto-expand), `:82` (`view`).
- **Right pane (`Files Changed` and `Terminal`) backed by R1B projections**:
  - `apps/desktop/src/features/inspection/mod.rs:8` (`workspace_view`).
  - `apps/desktop/src/features/inspection/workspace_view.rs:49` (`view`), `:119` (`collect_files`), `:176` (`files_pane` with file tree, R1C filters, unified/side-by-side `diff_mode` `:315`, `render_file_review` `:455` honoring `display.private` and project approval / `empty_diff_notice` `:615`), `:671` (`terminal_pane` using `terminal_line`).
  - `apps/desktop/src/features/projects/observer.rs:183`, `:491`: added `Worker::set_roots` and `preview_diff` lookup in `DetailData`.
- **Agent map, Usage, Accounts, Settings, Details**:
  - `apps/desktop/src/features/usage/mod.rs:116` (`reload_roots`), `:139` (`lane_header_tokens`), plus R1D usage charts, quota meters, and filters preserved.
  - `apps/desktop/src/features/inspection/agents.rs:142` (`view`), `:280` (`detail`), `:540` (`background`).
  - `apps/desktop/src/features/inspection/details.rs:20`, `:242`, `:291`.
  - `apps/desktop/src/features/transcript/shell.rs:1066` (`act`), `:2188-2196` (`r1f_tests`).

### 3. First-run source approval, immediate observation start, and Settings "Approved folders"

- **Retained storage profile removal & root cleanup**:
  - `crates/storage/src/lib.rs:298`: `Write::RemoveProfile { profile_id, next_active }`.
  - `crates/storage/src/database.rs:303-315`, `:710` (`remove_profile`), `:1297` (`remove_profile_cleans_up_unused_root_and_updates_active` unit test).
- **Read-only default-home discovery via R1A resolver (without reading credential/token or session file contents)**:
  - `crates/runtime/src/observation/discovery.rs:135-144`: `Root::provider`, `Root::path`, `Root::estimate_sessions` (directory scan only).
  - `crates/runtime/src/profiles.rs:282` (`ProfileRegistry::remove_profile`), `:810-836` (`DetectedHome`, `detected_default_homes`, `detect_homes_from_roots`), `:874` (`detect_homes_counts_sessions_without_reading_contents`), `:906` (`remove_profile_promotes_fallback_active_profile`).
- **Desktop onboarding UI, custom folder picker, immediate reload, and Settings approved folders**:
  - `apps/desktop/src/main.rs:16`, `:110-123`: detects default homes via `detected_default_homes()` when `profiles.profiles.is_empty()` and passes them to `Workspace::with_detected_homes` and attaches `AppHandle`.
  - `apps/desktop/src/features/inspection/onboarding.rs:67` (`welcome_card`: centered R1U welcome card listing detected homes with agent badges and session estimates, `"Show my sessions"` primary button, `"Choose another folder"`, and `"Not now"`), `:178` (`custom_folder_form` with provider toggle, path `text_input`, and native Windows browse fallback).
  - `apps/desktop/src/features/inspection/accounts.rs:314` (`approved_folders_card` inside `settings_view` with `"Remove"` per approved folder and `"Set up session folders"`).
  - `apps/desktop/src/features/transcript/shell.rs:304` (`with_app_handle`), `:310` (`with_detected_homes`), `:345` (`is_first_run`), `:985` (`remove_profile_by_id`), `:1006` (`approve_detected_homes`), `:1036` (`approve_custom_folder`), `:1389-1432` (`Action::RemoveProfile`, `Action::ApproveDetectedHomes`, and `detected_default_homes()` refresh).

### 4. Visual gate compatibility (`--r1c-launch <dir>`, dark/light/high-contrast/420px narrow)

- Code supports dark, light, high contrast (`Tokens`), 420px narrow drawer mode, and retains R1C/R1D/R1E accessibility keys and `--r1c-launch` loading path (`is_first_run()` stays false when sessions exist in the projection or profiles exist).
- Visual screenshot capture, headless verification scripts, and `--r1c-launch` manual/automated checks were **not run** per user scope (handed off to Codex).

## Ambiguity Choices Recorded

1. **Preserving R1C/R1E headless accessibility keys alongside R1U layout**: Kept R1C/R1E keys (`r1c-projects` as the first focusable control in the titlebar opening `r1c-projects-drawer` and focusing `r1c-projects-close`, `r1c-views`, `r1c-private` as a titlebar icon button, `r1c-project-search`, `r1c-next-profile`, `r1c-next-provider`, `r1e-filter-warnings`, `r1c-project-scroll`, `r1c-project-load-older`, `Live`/`Today`/`Earlier` headings, `r1c-status-usage`) so existing R1C/R1D/R1E verification scripts remain compatible on top of R1U.
2. **First-run gating**: `Workspace::is_first_run()` (`apps/desktop/src/features/transcript/shell.rs:345`) returns `true` only when `profiles.profiles.is_empty() && projection.catalog.is_empty() && !projection.loading && !first_run_dismissed && page == Page::Chat && selected.is_none()`. This ensures fixture binaries (`r1c-verify`, `r1d-desktop-verify`, `r1e-desktop-verify`) and explicit `--r1c-launch` workspaces open directly into the session view without being intercepted by onboarding.
3. **Consecutive tool grouping threshold**: In `apps/desktop/src/features/transcript/rows.rs`, 2 or more consecutive tool calls in `Page::Chat` group into a `"Used N tools"` disclosure card with inline diff previews (`diff_block`) when recorded, while single tool calls and `reveal_pending` targets can expand directly (`tool_group_anchor_for_row`).
4. **Custom folder selection in headless vs desktop mode**: Provided both a keyboard-editable `text_input` (`key("r1f-custom-path")`) with provider toggle and a native Windows folder dialog (`FolderBrowserDialog` fallback when running outside headless test environments), avoiding any new crate dependencies.
5. **Composer behavior in R1**: Kept the R1U composer frame in read-only mode via `read_only_composer` showing `"Chat arrives in R2"`.

## Build, Lint, Format & Unit Test Results

All commands run offline from `D:\Documents\Dev\Saleh Shakib\personal\agent-lens-wt-r1f` after the final edit:

- `C:/Users/PC/.cargo/bin/cargo.exe fmt --all -- --check` -> **exit code 0**
- `C:/Users/PC/.cargo/bin/cargo.exe clippy --workspace --all-targets --all-features --offline --locked -- -D warnings` -> **exit code 0**
- `C:/Users/PC/.cargo/bin/cargo.exe build --workspace --all-targets --offline -j 2` -> **exit code 0**
- `C:/Users/PC/.cargo/bin/cargo.exe build -p agent-lens --all-targets --offline --features dev-fixtures -j 2` -> **exit code 0**
- `C:/Users/PC/.cargo/bin/cargo.exe test --workspace --offline -j 2` -> **exit code 0**
  - `agent_lens` unit tests: 2 passed (`first_run_condition_and_dismissal`, `approve_detected_and_remove_profile_roundtrip`)
  - `agent_lens_runtime` unit tests: 5 passed (including `detect_homes_counts_sessions_without_reading_contents`, `remove_profile_promotes_fallback_active_profile`)
  - `agent_lens_storage` unit tests: 3 passed (including `remove_profile_cleans_up_unused_root_and_updates_active`)
  - `agent_lens_platform`, `agent_lens_ui`: 0 tests, compiled cleanly

## NEED_FETCH

None (all changes implemented with existing workspace crates).

## Open Questions / Handoff to Codex

1. Run `scripts/check-rust.ps1`, R1C/R1D/R1E headless verification scripts, and `--r1c-launch` visual captures (dark, light, high contrast, 420px narrow, and welcome-card first-run state) to complete R1F evidence and confirm all keybindings/assertions under the updated R1U chrome.
2. Verify `FolderBrowserDialog` UX interactively on Windows desktop (outside headless mode) and confirm `docs/evidence/r1f/README.md` meets the R1F visual gate criteria.
