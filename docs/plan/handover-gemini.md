# Agent Lens handover for Gemini 4 Hydrogen

## 1. What Agent Lens is and what you are building

Agent Lens is a native Rust desktop app that lets people follow coding agents across projects and eventually chat with them from one window. Claude Code and Codex supply data through separate adapters that share a normalized session and event model. The app uses the Rune GPU UI framework. Windows 11 x64 is the current implementation and verification target. macOS and Linux are planned.

You own R1D (Usage, context, and limits), followed by R1E (signals, parent navigation, and read-only profiles). Codex owns R1C (desktop observation surfaces). This handover assigns no R2 or later phase. The old VS Code extension is archived at `extension-final` (`21e5e80`).

## 2. Current status

Snapshot on 2026-11-30 from local `main` at `14f08f4`, its merge history, the implementation checklists, and `git worktree list`. GitHub's live open PR list was unavailable from the handover sandbox. Dashes indicate no PR identified in this snapshot. Check GitHub before taking ownership.

| Phase | State | PR |
| --- | --- | --- |
| R0A | Merged. Four of five boxes checked. Native clipboard, Narrator and real IME checks still need the user. | #19 |
| R0B | Merged. All four boxes checked. | #23 |
| R0C | Merged. All four boxes checked. | #25 |
| R1A | Merged. All four boxes checked. | #27 |
| R1B | Merged. All three boxes checked. | #29 |
| R1U | Merged and direction approved. Menu and model-picker follow-up merged. The reference-study box is still open in the plan, and `docs/design/references.md` exists. | #28, #30 |
| R1C | Active with Codex on `r1/phase-c` at `../agent-lens-wt-r1c`. Four boxes open on `main`. | — |
| R1D | Assigned to Hydrogen. Five boxes open. Full work waits for R1C. | — |
| R1E | Assigned to Hydrogen. Four boxes open. Work waits for R1D. | — |
| R2A–R2J (including R2D1 and R2D2), R3A–R3D, R4A–R4C, R5A–R5C | Planned. All checklist boxes open in the snapshot. | — |
| Windows CI and root README | CI and rewritten README merged. | #26, #31 |

Read [the plan index](README.md), the [R1 implementation plan](implementation/r1-implementation.md), [open decisions](open-decisions.md), and the phase evidence before working. Use the checkout's current checkboxes and merge history when they differ from this snapshot. The [R0A evidence](../evidence/r0a/README.md#needs-manual-check) records the separate user checks.

## 3. Rules for Gemini

1. Use agent-neutral names for common UI and domain types. Keep provider translation in adapters, process authority in the runtime and platform boundary, and views over the shared projections. Keep the directions in [architecture](07-architecture.md) and `scripts/check-rust.ps1`. The root Cargo workspace currently contains `apps/desktop` and the platform, runtime, storage and UI crates. The plans also name logical `features/*` areas. Check the current source layout and treat any implementation of those areas as owned by the phase that names them.
2. Show tokens, context and limits only. Do not add cost or currency fields, estimates, or USD displays. Keep unknown or unverified capabilities unavailable with a reason. Use [the counting rules](06-usage-and-limits.md), including provider-specific semantics and independent windows.
3. Use the approved neutral [R1U design direction](../design/direction.md) and the shared `crates/ui` kit, tokens and component behavior for every surface. Cover focus, keyboard access, light, dark, high contrast, narrow layout and reduced motion where relevant. Avoid one-off styles. MIT-licensed rune-kit or small opencode-rune code reuse is allowed with license and attribution in `THIRD_PARTY_NOTICES.md`; get the notice change included in scope before editing it. Keep the OpenCode name and logo out of product branding.
4. Follow [security and privacy](14-security.md) and [accounts and profiles](12-accounts.md). Authentication goes through the official CLI. Never read, copy, write, inspect or commit provider credential, token or key files. Never use real `~/.claude`, `~/.codex` or other everyday provider homes for tests or probes. Use synthetic or scrubbed fixtures, disposable workspaces and isolated per-child homes. Before a live probe, confirm that ambient authentication or shared storage cannot redirect it to an everyday profile. Inspect only allowlisted artifacts and scrub identity, paths and sensitive output before saving evidence. Prompt the user to handle any official sign-in.
5. Check live worktrees, open PRs and ownership before every phase. Keep one branch, worktree and PR per phase. Do all changes on the assigned branch in its worktree, stage only phase-owned files and its checklist/evidence, and keep Codex's branch, worktree and owned paths off limits. If a shared shell file contains overlapping work, get a path-level agreement first. Never force-push or push directly to `main`. Merge with `gh pr merge --merge` only after review and green CI. Confirm the PR is merged before removing the worktree or deleting either branch.
6. On this PC, GitHub CLI operations use the `salehshakib` account. Bind the session without printing the token:

   ```powershell
   $env:GH_TOKEN = gh auth token -u salehshakib
   if ($LASTEXITCODE -ne 0 -or -not $env:GH_TOKEN) { throw 'GitHub authentication is unavailable.' }
   gh api user --jq .login
   ```

   The response must be `salehshakib`. The repository's Git credential helper already pins this account. Keep the token out of transcripts, evidence and command output. Use a user or Claude shell for GitHub operations when the coding-agent sandbox cannot do them.

**Design rule for every UI phase (added 2026-11-30):** build screens from the R1U composition, not from bare cards and buttons, and before reporting Done capture the regular executable (not only fixtures or design scenes) and compare it with the matching R1U capture.

## 4. Setup on this PC

1. **User prerequisite.** Launch Gemini 4 Hydrogen through a local coding-agent tool with access to read and write the phase worktree and run Cargo, PowerShell, Git and `gh`. The Gemini CLI is one option if the selected tool and account can run the requested model locally. The `gemini-api` CLI alone makes remote model or managed-agent calls and cannot edit this checkout or run these local checks. Verify tool and model access before assigning the phase. Some sandboxed agents will need the user or Claude to run the Git, network or live Windows steps in an authorized local shell.
2. Use Windows 11 x64, Git for Windows, GitHub CLI, PowerShell, Rustup and Visual Studio 2022 Build Tools with **Desktop development with C++**, MSVC and the Windows SDK. The existing primary checkout is `D:\Documents\Dev\Saleh Shakib\personal\agent-lens`. The Cargo binaries are in `%USERPROFILE%\.cargo\bin`. Run the following in a PowerShell session from that checkout. Use a Visual Studio developer shell if the linker is missing.

   ```powershell
   Set-Location -LiteralPath 'D:\Documents\Dev\Saleh Shakib\personal\agent-lens'
   $env:Path = "$(Join-Path $env:USERPROFILE '.cargo\bin');$env:Path"
   git --version
   gh --version
   rustup toolchain install 1.99.1-x86_64-pc-windows-msvc --component clippy,rustfmt --no-self-update
   rustup show active-toolchain
   cargo --version
   ```

3. Prefetch from the chosen phase worktree using an authorized network shell. Build and check from that same worktree. Keep the lockfile in use and do development checks offline. The check script enforces dependency directions, formatting, all-target/all-feature Clippy with warnings denied, and the locked workspace build. Windows CI runs that script and locked workspace tests in [the Rust workflow](../../.github/workflows/rust.yml).

   ```powershell
   cargo fetch --locked
   cargo build --workspace --offline --locked
   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1
   cargo test --workspace --offline
   ```

4. Build and open the isolated preview for design work. The first app command opens a native window. The next two save a screenshot and accessibility/element tree to the temporary folder. Use the phase evidence folder for captures you intend to commit.

   ```powershell
   cargo build --offline --locked --features dev-fixtures
   .\target\debug\agent-lens.exe --scene rune-chat --theme dark
   .\target\debug\agent-lens.exe --scene rune-chat --theme dark --size 1440x900 --tree "$env:TEMP\agent-lens-chat.json" --snap "$env:TEMP\agent-lens-chat.png"
   .\target\debug\agent-lens.exe --scene rune-chat --theme dark --size 420x760 --scale 1 --fps 60 --script docs/evidence/r1u/keyboard.json --at mark:open --tree "$env:TEMP\agent-lens-keyboard.json"
   ```

   See [the R1U capture script](../evidence/r1u/capture.ps1) for additional themes, viewport sizes and replay commands. A headless tree supports automated focus and accessibility inspection. Schedule native Narrator, clipboard, IME or other Windows checks with the user where the phase requires them.

## 5. Run one phase

1. **Confirm ownership and prerequisites.** Read section 6 and the phase's checklist, **Verify**, **Codex work order**, and linked topic files. Use the [work order template](implementation/codex-work-order.md) for the operating pattern. Start at the primary checkout in section 4. Run the GitHub authentication commands in section 3, then check both the local worktrees and remote PRs:

   ```powershell
   $repo = (git rev-parse --show-toplevel).Trim()
   git -C $repo status --short --branch
   git -C $repo worktree list
   gh pr list --repo salehshakib/agent-lens --state open --limit 100 --json number,headRefName,baseRefName,title,url
   git -C $repo fetch origin main
   git -C $repo log main --oneline -20
   git -C $repo log origin/main --oneline -20
   ```

   Resolve PR or worktree conflicts before creating anything. Record the base SHA and the phase's actual owned files. Use `origin/main` after the fetch even if the primary worktree's local `main` is behind.

2. **Create the phase worktree.** The commands below select R1D. For R1E use `$phase = 'r1e'` and `$branch = 'r1/phase-e'` after completing the R1D report and taking the next assignment. Resume a worktree already assigned to you by checking its branch, cleanliness and base. A worktree that belongs to someone else is a stop condition.

   ```powershell
   $phase = 'r1d'
   $branch = 'r1/phase-d'
   $parent = Split-Path -Parent $repo
   $worktree = Join-Path $parent "agent-lens-wt-$phase"
   git -C $repo worktree add -b $branch $worktree origin/main
   if ($LASTEXITCODE -ne 0) { throw 'Worktree creation failed.' }
   Set-Location -LiteralPath $worktree
   git branch --show-current
   git rev-parse HEAD
   $evidence = "docs/evidence/$phase"
   New-Item -ItemType Directory -Force -Path $evidence | Out-Null
   ```

3. **Write the checklist before coding.** Copy the phase checklist into `docs/evidence/r1d/README.md` or `docs/evidence/r1e/README.md` as numbered entries. Record the commit, scope, dependency status, planned verifier commands, user/Claude steps and any withheld verification. A pre-R1C R1D start uses the same worktree and the full checklist, with blocked items marked open. Keep the phase checkbox changes for verified items only.
4. **Build the owned work and verify it.** Apply section 6 in checklist order. Prefer the existing entry points and existing test coverage. Use existing verifier examples or phase-specific fixture replay and capture where the work order calls for them. Add new test cases only if the user requests them. For reference, the R1B replay command exercises `crates/runtime/examples/r1b-verify.rs`:

   ```powershell
   cargo run --offline --locked -p agent-lens-runtime --example r1b-verify
   ```

   For each verification, record the exact command or manual procedure, results and the relevant repository-relative `file:line`. For live routes also record Windows version, executable/version, effective disposable scope and sanitized results. Obtain the user's or Claude's result for a required check the agent cannot perform.
5. **Run the gates and save output.** Run the commands below from the phase root. Append the exact phase verifier and its output to the same log. Record the exit code immediately after each native command. Inspect the whole log for private data before staging. Where a provider probe produces private output, save only a bounded, scrubbed excerpt.

   ```powershell
   $log = "docs/evidence/$phase/checks.txt"
   'powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1' | Set-Content -Encoding UTF8 $log
   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1 2>&1 | Tee-Object -FilePath $log -Append
   $rustExit = $LASTEXITCODE
   "exit $rustExit" | Add-Content -Encoding UTF8 $log
   'cargo test --workspace --offline' | Add-Content -Encoding UTF8 $log
   cargo test --workspace --offline 2>&1 | Tee-Object -FilePath $log -Append
   $testExit = $LASTEXITCODE
   "exit $testExit" | Add-Content -Encoding UTF8 $log
   if ($rustExit -ne 0 -or $testExit -ne 0) { throw 'Workspace checks failed. See checks.txt.' }
   ```

6. **Reconcile the checklist.** Tick only complete and verified items in the evidence and in the matching section of `docs/plan/implementation/r1-implementation.md`. Editing the plan is limited to the active phase's verified checkboxes. Leave deferred steps open. Before closing R1D, ensure the R1C merge is incorporated in the phase branch and repeat verification against that base. For a pre-R1C start, keep the worktree and branch available at a clean local checkpoint if needed. Report in-scope progress and wait for R1C before integration, final checks and the phase PR.
7. **Commit and open the PR.** Make sure the worktree branch is the assigned phase branch and every changed and untracked path belongs to it before staging. Abort staging if you see someone else's changes. Inspect the staged diff before committing and verify the worktree is clean afterward. Use Git and GitHub from an authorized shell.

   ```powershell
   git branch --show-current
   git status --short --untracked-files=all
   git diff --check
   git add --all
   git diff --cached --check
   git diff --cached --name-status
   git diff --cached
   ```

   Once the staged diff is verified, run:

   ```powershell
   $title = switch ($phase) {
       'r1d' { 'R1D: Usage, context, and limits' }
       'r1e' { 'R1E: Signals, parent navigation, and read-only profiles' }
       default { throw 'Phase is outside this handover.' }
   }
   git commit -m $title
   if ($LASTEXITCODE -ne 0) { throw 'Commit failed.' }
   git push -u origin $branch
   if ($LASTEXITCODE -ne 0) { throw 'Phase branch push failed.' }
   gh pr create --repo salehshakib/agent-lens --base main --head $branch --title $title --body-file "$evidence/README.md"
   ```

8. **Wait for review and Windows CI.** Confirm the PR's head is your branch and the base is `main`. Get review approval on the current head and confirm CI is green before merging. Address review and failures within phase scope, then repeat checks on the new head. If a privileged action is unavailable, ask the user or Claude to run it and confirm the result.

   ```powershell
   $pr = gh pr view $branch --repo salehshakib/agent-lens --json number --jq .number
   gh pr view $pr --repo salehshakib/agent-lens --json state,reviewDecision,baseRefName,headRefName,headRefOid,url
   gh pr checks $pr --repo salehshakib/agent-lens --watch
   ```

   After the gates pass, capture the verified head and merge it:

   ```powershell
   $verifiedHead = (git rev-parse HEAD).Trim()
   gh pr merge $pr --repo salehshakib/agent-lens --merge --match-head-commit $verifiedHead
   gh pr view $pr --repo salehshakib/agent-lens --json state,mergedAt,mergeCommit,url
   ```

9. **Confirm and clean up.** Require `state: MERGED` and verify the phase head is included in updated `origin/main`. Check the phase worktree is clean, including untracked files. Verify `$worktree` resolves to the intended sibling folder, and `git worktree list` pairs it with `$branch`. Leave the directory before removing it. Use no force options. If GitHub already deleted the remote branch, record that outcome. Preserve the worktree and branch if the checks fail.

   ```powershell
   $state = gh pr view $pr --repo salehshakib/agent-lens --json state --jq .state
   if ($LASTEXITCODE -ne 0 -or $state -ne 'MERGED') { throw 'PR merge is unconfirmed.' }
   git -C $repo fetch origin main
   if ($LASTEXITCODE -ne 0) { throw 'Could not refresh origin/main.' }
   git -C $repo merge-base --is-ancestor $verifiedHead origin/main
   if ($LASTEXITCODE -ne 0) { throw 'Phase head is missing from origin/main.' }
   git -C $worktree status --short --untracked-files=all
   git -C $repo worktree list
   Resolve-Path -LiteralPath $worktree
   ```

   After reviewing those results:

   ```powershell
   Set-Location -LiteralPath $repo
   git worktree remove $worktree
   if ($LASTEXITCODE -ne 0) { throw 'Worktree removal failed.' }
   git branch -d $branch
   if ($LASTEXITCODE -ne 0) { throw 'Local branch deletion failed. Preserve the branch and report.' }
   $remoteBranch = git ls-remote --heads origin "refs/heads/$branch"
   if ($LASTEXITCODE -ne 0) { throw 'Could not check the remote branch.' }
   if ($remoteBranch) {
       git push origin --delete $branch
       if ($LASTEXITCODE -ne 0) { throw 'Remote branch deletion failed.' }
   }
   git worktree list
   ```

10. **Report and stop at the assignment boundary.** Use section 7. After R1D, stop and report before taking R1E.

## 6. Assignments in order

### R1C handoff from Codex

1. From the primary checkout, fetch as in section 5. Inspect merge history and the R1C evidence on the merged base:

   ```powershell
   git log main --oneline --first-parent -20
   git log origin/main --oneline --first-parent -20
   git log origin/main --oneline -- docs/evidence/r1c/README.md
   git show origin/main:docs/evidence/r1c/README.md
   git show origin/main:docs/plan/implementation/r1-implementation.md
   gh pr view r1/phase-c --repo salehshakib/agent-lens --json number,state,baseRefName,mergeCommit,url
   ```

   Look for the merge into `main`, completed R1C boxes and the evidence on `origin/main`. Expect file/line references and the recorded **Verify** results. If GitHub cannot look up a deleted head by branch, use the PR number shown by the merge commit. A local R1C branch, commits in its worktree or an open PR are insufficient. If R1C is merged but required evidence is absent, ask Codex or the user to reconcile it before integrating.
2. R1C supplies the observed session catalog views, exact session links, shared read-only projections and the native Usage entry point. R1D connects its own ledger and usage presentation to that entry point, using R1B identities and scopes as the input. R1E consumes R1C's session header, Timeline lane header, Agent map and sidebar for evidence links, focus and exact parent navigation. R1E also uses R1D's Usage scopes and ledger/context data and R1B's exact ancestry. Read the merged implementations identified by the evidence to find the real wiring paths.
3. If you started R1D early, checkpoint only reviewed R1D work locally and incorporate the fetched `origin/main` on `r1/phase-d` with `git merge origin/main` after confirming the R1C merge. Inspect the resulting diff against `origin/main` and rerun all checks. Stop on any conflict that requires a change to an R1C-owned path or an unresolved contract decision.

### Assignment 1. R1D — Usage, context, and limits

1. **Start and scope.** Use `r1/phase-d` at `../agent-lens-wt-r1d`. R1B is merged. Full R1D starts after R1C is merged. Own the usage ledger, quota workers and `features/usage` (or their actual equivalents on the merged base), plus `docs/evidence/r1d/` and R1D's verified checklist boxes. Do not edit `features/projects`, `features/transcript`, R1B reducers, R1C's observation part of `features/inspection` or any other file Codex owns. Use the existing Usage entry point on the merged base. Ask for a handoff decision if integration would require a protected path.
2. **Early start, if the user authorizes it.** Use the same branch and worktree. Implement item 1's standalone ledger/counting and bounded backfill against merged R1B inputs. Prepare the quota worker logic from items 3–5 that can run offline without R1C, including threshold/deduplication and sample retention, the structured and text parser for historical `/usage` frames, and allowlisted relay snapshot handling with disposable fixtures. Keep this work in R1D-owned ledger/worker modules or `docs/evidence/r1d/`. Defer native Usage routing and view integration, notification delivery and navigation, and end-to-end refresh and relay qualification. Do not change R1C's branch, worktree or files, shared observation wiring, `features/projects`, `features/transcript` or R1B reducers. Do not add temporary contracts that would require changes to R1C. Leave incomplete boxes open and hold the PR until the full phase gates pass.
3. **Read.** Start with the [R1D phase](implementation/r1-implementation.md#r1d), then [usage and limits](06-usage-and-limits.md), [Claude sources](02-claude-code-data.md), [Codex sources](03-codex-data.md), [session model](04-session-model.md), [Usage detail](08-ui.md#usage-detail), [accounts](12-accounts.md), [security](14-security.md), and [CLI evidence](cli-evidence.md#usage). No dependency fetch is expected beyond the existing lockfile unless the plan needs a chart crate. Ask before adding a new dependency that changes the approved plan. The two implementation passes are items 1–2 for the ledger and Usage view, then items 3–5 for notifications, refresh and relay.
4. **Checklist.** Copy these five items into `docs/evidence/r1d/README.md` and keep the implementation plan's scope:

   1. Count provider-reported token categories using the source-specific rules. Deduplicate repeated responses, copied records, parent/child evidence, Codex cumulative vs per-turn observations, and replays after generation change. Backfill bounded historical aggregates by date, project, profile, provider, model, and lane as applicable.
   2. Present daily and scoped totals, an accessible chart and data table, model/effort provenance, context fill and capacity, and 5-hour/weekly limits with reset, provenance, age and unavailable states. Treat windows independently and keep tokens, context, and percentages as the displayed units.
   3. Add opt-in quota notifications for eligible active profiles using the thresholds and deduplication rules in the [limits design](06-usage-and-limits.md#account-quotas-and-status-line-relay). Link each notification to its exact Usage scope.
   4. Port Claude local Refresh limits to its own worker using `claude -p "/usage"` passed by argv to the verified native executable. The Phase E Windows probe on 2.1.330 observed zero model turns and decoded `usage_report.rate_limits.limits` for both windows. Prefer the verified structured shape and retain the recorded text fallback. Reverify the installed Rust app's signed-in route before enabling it. Gate scheduling and explicit refresh on a configured home and eligible CLI and keep a failed refresh from displacing a prior eligible sample.
   5. Offer the consented Claude status-line relay as a fallback using allowlisted snapshot data, atomic writes, chaining, and reversible install. Preserve prior provider settings and behavior, detect concurrent edits or precedence conflicts, and remember declined consent. Keep quota samples scoped to the verified account/profile, provider bucket and window.

5. **Verify.** In an offline replay, match both providers' token totals, date rolls, skipped unknowns and quota windows to hand counts. Verify one opt-in quota alert for a jump across both thresholds, suppression for stale data and a new eligible alert after reset. In an authorized signed-in disposable Claude home, compare the official `/usage` windows and reset times, confirm zero model turns, record the scrubbed actual output frame and fail a refresh with a prior eligible sample still present. In a temporary profile install, chain and remove the relay. Confirm prior settings and status output are restored and two homes stay isolated.
6. **User or Claude outside the sandbox.** The work order has no separate design gate. On Windows have the user authorize a fresh disposable Claude home and handle official sign-in. Have the user or Claude run the live `claude -p "/usage"` check from the verified native CLI and the Rust app's scoped refresh route, and perform relay installation, chaining and removal in the temporary profile. Supply the observed windows, reset, zero-turn and failure results plus the sanitized frame. If a native notification or accessibility check needs a real Windows desktop, have the operator record the outcome. Ask the operator to run Git/GitHub and `cargo fetch --locked` when blocked by the sandbox. Keep unverified live routes gated and the affected boxes open pending evidence.
7. **Done when.** All five boxes are verified with `file:line` in `docs/evidence/r1d/README.md`, the Verify steps are recorded, and the gates pass with output in `docs/evidence/r1d/checks.txt`. Finish review, green Windows CI, merge and clean-up per section 5. Report the result and stop. R1E waits for this merge.

### Assignment 2. R1E — Signals, parent navigation, and read-only profiles

1. **Start and scope.** Use `r1/phase-e` at `../agent-lens-wt-r1e` after R1D is merged and the user resumes you for R1E. Check `git log origin/main --oneline --first-parent -20` and `git show origin/main:docs/evidence/r1d/README.md`. R1B, R1C and R1D must be merged. Own the shared shell projections and actions for signals, parent navigation and profile settings, plus `docs/evidence/r1e/` and R1E's verified checklist boxes. Do not edit the R1D ledger or R1A/R1B adapters. Only touch the merged R1C surfaces where the R1E projections/actions require wiring and no other agent owns the edit. Keep native sign-in/sign-out and verified-probe enablement with R2J.
2. **Read.** Start with the [R1E phase](implementation/r1-implementation.md#r1e), [run signals](04-session-model.md#run-signals), [delegation and files](05-subagents-and-files.md), [usage/context](06-usage-and-limits.md), [UI signals](08-ui.md#run-signals), [parent navigation](08-ui.md#parent-navigation), [accounts](12-accounts.md), [security](14-security.md) and [R2J](implementation/r2-implementation.md#r2j). Use the R1C and R1D merged evidence to locate the existing actions and projections. No extra prefetch is expected beyond the locked workspace.
3. **Checklist.** Copy these four items into `docs/evidence/r1e/README.md`:

   1. Derive Possible loop per lane, the three Done without checks outcomes for completed root turn trees, and High/Critical context levels. Preserve polling and confirmed edit/check distinctions, reset on compaction, expose configurable thresholds/ignore settings, and keep optional context alerts off by default.
   2. Project warning labels, grouped repeated rows, evidence links, Signals and Has warnings filters, and generation-safe counts for Stats. Provide exact Open parent from session header, Timeline lane header, Agent map and sidebar with a multi-launch chooser, highlight/focus, and Back.
   3. Add local profile settings, active and unassigned scope, saved-home metadata, read-only Accounts state, last check and Unknown reason. Offer user-initiated official status in a scoped terminal. Keep verified-probe enablement in R2J.
   4. Keep observed model and effort tied to their evidence source, with a missing state when unrecorded. Include stable profile labels on session rows, usage and model views, and Agent map.

4. **Verify.** Use mixed parent/child and profile fixtures for loop threshold and reset, changed polling output, all three checks outcomes, ignored docs edits, context threshold and compaction, and one alert per applicable epoch. Verify exact parent navigation for every lane relation and multiple launches. Verify Back restores the precise row and filters. Inspect simulated signed-out status, unverified Unknown and unassigned scope. Record timings, offline replays, authorized disposable CLI checks and open coverage with reasons. R2 consumes the catalog, projections, ledger and profile IDs.
5. **User or Claude outside the sandbox.** The work order has no separate design gate. It lists official status in a scoped terminal and native signed-out and Unknown checks outside the sandbox. Use separate approved disposable profiles for live CLI checks. If the operator needs a real-profile confirmation under the work order, the user handles it through the official CLI and returns a scrubbed observation. Gemini must never probe ordinary provider homes or inspect credentials. Ask the user or Claude for native Windows focus, status-terminal or screen-reader checks when required to verify behavior beyond headless output, and for Git/GitHub when the sandbox blocks it. Record which operator checks ran and which are still open.
6. **Done when.** All four boxes are verified with `file:line` in `docs/evidence/r1e/README.md`, the Verify steps and handoff coverage are recorded, and the gates pass with output in `docs/evidence/r1e/checks.txt`. Finish review, green Windows CI, merge and clean-up per section 5, then report.

### Assignment 3. R1F — Real app on the approved design, and first-run source approval

1. **Start and scope.** Use `r1/phase-f` at `../agent-lens-wt-r1f` after R1E is merged and only if your usage limit allows; otherwise the user gives R1F to Codex. Read the [R1F phase](implementation/r1-implementation.md#r1f) and follow its Owns / must-not-edit lines.
2. **Why it exists.** After R1C the regular app showed a plain card layout and no sessions. The approved look exists only as design scenes (`crates/ui/src/design/`, captures in `docs/evidence/r1u/`). R1F moves that look into the real app and adds the first-run "Show my sessions" approval.
3. **Checklist.** Copy the four R1F items into `docs/evidence/r1f/README.md`.
4. **Visual gate.** Capture the regular executable with `--r1c-launch <isolated dir> --snap`, compare each screen with its R1U capture in `docs/evidence/r1f/compare-*.png`, and list every remaining difference. Do not report Done while they differ without a reason.
5. **Done when.** All boxes verified with file:line, compare images recorded, checks pass, Claude has sent the user the real-app screenshots and the user approved them.

### Later, optional

These phases require a separate assignment and a fresh ownership check.

1. [R5A](implementation/r5-implementation.md#r5a) researches Gemini CLI formats and capabilities. Full acceptance uses R1 contracts and R2/R3 evidence. Documentation and offline capture preparation can be scoped to `docs/evidence/r5a/` before that, with explicit authorization for live disposable probes.
2. [R4A](implementation/r4-implementation.md#r4a) handles Windows per-user packaging. Full acceptance waits for R2/R3 on the supported version matrix and release format, brand and signing approval. Format-independent payload inventory can precede those decisions within packaging evidence scope.
3. [R2A](implementation/r2-implementation.md#r2a) handles Claude CLI route proof and transport/ownership. Full work waits for R1. Any early route fixture or offline verifier preparation needs agreement with the R2 owner and must be isolated from app runtime and shared R1 work.

## 7. What to report

1. Identify the phase, branch, worktree, base and final commit. Report the PR number, link, current state, Windows CI result and cleanup status when applicable.
2. Number each checklist item as in the phase. Give **Done** or **Not done**, the repository-relative `file:line`, the observed verification result and the reason for any open item. Link `docs/evidence/r1d/README.md` or `docs/evidence/r1e/README.md` and the matching `checks.txt`. Include the commands and exit codes for the workspace checks and phase verifier, plus sanitized excerpts for failures. Identify checks that were skipped.
3. Report manual checks, timing or coverage limits, and any unavailable provider behavior. Include **Open questions**, **Needs the user or Claude**, and **NEED_FETCH** where applicable. For each blocker give the exact approval, command, environment or evidence needed. Say when R1D is early work and name the items pending R1C integration.
4. After R1D, send the report and stop. After R1E, include the evidence and the catalog, projection, ledger and profile surfaces handed to R2.

## 8. When to stop and ask

1. A plan ambiguity changes the supported behavior, authority or acceptance criteria. Present the source lines, the decision and what is blocked. Ask for a design decision before changing the approved UI direction, account behavior or release policy.
2. A branch, worktree, file or logical feature area belongs to another agent, or integration requires edits beyond **Owns**. Report both owners and the exact paths. Wait for a path-level decision. If open PR ownership cannot be checked, ask the user or Claude to verify it before taking the phase.
3. A crate or locked Git dependency is missing. Record `NEED_FETCH`, the failing command and missing dependency, and request `cargo fetch --locked` in the phase worktree from an authorized network shell. Keep the pinned toolchain and lockfile.
4. A live route needs an account, sign-in, native Windows checks, signing, or release authority. Request the exact operator action and the allowable evidence. Use an approved disposable environment. Preserve gates until the evidence exists.
5. Review, required CI or merge confirmation is missing, or the worktree is dirty at cleanup. Leave the branch and worktree intact. Report the failing gate and any in-scope correction you can make.

## 9. Copy-paste first prompt for Gemini 4 Hydrogen

```text
You are Gemini 4 Hydrogen in a local coding agent with PowerShell and access to the Agent Lens checkout at D:\Documents\Dev\Saleh Shakib\personal\agent-lens.

Read the handover at docs/plan/handover-gemini.md in the primary checkout (main) and the R1D section of docs/plan/implementation/r1-implementation.md in the primary checkout. Check git worktree list and open GitHub PRs, then confirm R1C's merge into main and read docs/evidence/r1c/README.md on the merged base.

Start R1D in ../agent-lens-wt-r1d on r1/phase-d, based on fetched origin/main. Use the primary checkout for read-only inspection and Git worktree coordination. Make all phase edits in the R1D worktree. Codex owns R1C. Do not touch its branch, worktree, paths, features/projects, features/transcript, or the R1B reducers.

If R1C is merged, complete the full R1D checklist. If it is still open, I authorize the early scope in section 6 only. Work on the standalone R1D usage ledger and offline quota worker logic using merged R1B inputs and disposable fixtures. Defer view wiring, notification delivery/navigation and live qualification. Keep the same branch and worktree. Report the checkpoint if R1C has not merged when the early scope is ready. Hold integration and the phase PR until R1C is merged and incorporated.

Start with the numbered checklist in docs/evidence/r1d/README.md. Save check and verifier output in docs/evidence/r1d/checks.txt. Request the user or Claude operator checks for live Windows, official CLI sign-in and authorized disposable homes. Never inspect credentials or use everyday provider homes. Tick only verified items. For the complete phase follow the review, green CI, merge and cleanup steps in the handover.

Report each R1D item with status, file:line and verification output. Include open questions, any operator steps and the PR/CI state. Stop after R1D and wait for me before starting R1E.
```
