# R2 implementation — Daily Claude Code chat

[← R1](r1-implementation.md) · [Plan index](../README.md) · [R3 →](r3-implementation.md)

R2 makes Agent Lens the primary chat surface for the user's daily Claude Code workflow. Its input is the R1 catalog, common reducer, desktop views, and profile model. Each phase has one implementation owner. Review the [recorded M2 compatibility evidence](../cli-evidence.md) before probing the installed CLI. Mark each result by executable, version, OS and verified action. A flag in help establishes a candidate route.

## R2A

**CLI proof and ownership.** Own the route evidence, Claude transport entrypoint and writer identity contract.

- [ ] On the installed official Claude CLI, confirm the locally recorded minimum version gate of 2.1.330 and verify the capabilities again when the binary or version changes. Resolve the native executable and use `claude -p --input-format stream-json --output-format stream-json` with the applicable verified flags. Track each startup flag and runtime result separately.
- [ ] Check bidirectional stdin/out, UTF-8 framing, user acknowledgments, supported deltas, result/usage frames, session ID, exact fresh claim and resume after writer release. Identify active, stale, and ambiguous owners across an authorized disposable terminal and desktop launch, with a fresh ownership check at dispatch.
- [ ] Confirm the stdio approval bridge and immediate safe failure for an unsupported route. Record the exact `can_use_tool` request and correlated Allow/Deny behavior for a harmless request. Verify interrupt, targeted child/task Stop, and registered background-session Stop as separate capabilities.
- [ ] Verify effective user/project/local/managed settings, `CLAUDE.md`, memory, skills, plugins, hooks, MCP, and native command discovery with harmless markers. Exercise `/compact`, `/fast` and leading `!` only through candidate provider routes for testing. Record exact official interactive handoff availability and missing native support.
- [ ] Define ownership and version criteria for each operation, binding approved profile, cwd/worktree, exact recorded session, connection epoch and latest eligible turn. Store bounded scrubbed frame examples and capability reasons with synthetic IDs.

**Verify.** Repeat the authorized Windows disposable CLI exercise from [chat runtime](../17-chat-runtime.md). Capture acknowledgments, exact resume, local controls, targeted cancellation results and owner release. Record evidence or explicit unavailable status for each route. Replay recorded shapes offline before a later phase consumes them. Run platform probes independently before enabling a corresponding macOS/Linux control.

**Codex work order.**
- Branch and worktree: `r2/phase-a` · `../agent-lens-wt-r2a`
- Depends on: R1 (catalog, reducer, profile model)
- Owns: the Claude transport entrypoint, writer identity contract and route evidence fixtures; must not edit: `features/*`, `crates/ui`
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: live official Claude CLI probes (version gate, stream-json, approval bridge, interrupt/Stop, settings discovery) and the authorized disposable terminal and desktop launch; Codex builds the probe harness and replay fixtures
- User gate: none
- Effort: high — CLI transport, writer ownership and process control
- Done when: every checklist box is checked with file:line in `docs/evidence/r2a/README.md`, checks pass, and the Verify steps are recorded.

## R2B

**Chat shell and send.** Own `features/chat` shell/composer and the runtime send path after R2A verifies ownership and transport.

- [ ] Make Chat the native primary route and open/reveal one tab per conversation. Scope New chat to an approved project and active profile. Resolve `/resume` and sidebar Continue from the same exact catalog identity and prevent a second owned writer.
- [ ] Hold a temporary conversation key until the provider confirms the session ID. On a busy, stale, missing or incompatible session, retain the draft and explain whether Observe, released-writer retry or official handoff is eligible. Offer a new conversation as an explicit action.
- [ ] Create a multiline composer and pending prompt with a local attempt ID. Send via bounded typed frames and settle on a verified acknowledgment or unique durable record. Preserve the draft after failure and mark uncertain delivery on disconnect. Recovery checks recorded history before an explicit retry.
- [ ] Keep independent tabs, drafts, anchors, inspection routes, and ineligible UI states. Gate sending behind a verified fail-closed approval behavior until R2F enables the decision path. Preserve provider settings on the supported route.

**Verify.** Script New, Send, Continue, one-tab deduplication, competing writer and draft isolation against deterministic fixtures. Replay an acknowledgment loss, duplicate frame and same-session restart. In disposable live use, verify fresh chat, exact continuation and the unavailable reason while the official client owns the session.

**Codex work order.**
- Branch and worktree: `r2/phase-b` · `../agent-lens-wt-r2b`
- Depends on: R2A merged (ownership and transport verified)
- Owns: `features/chat` shell and composer and the runtime send path; must not edit: the R2A transport contract, `features/*` outside chat
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: disposable live check of fresh chat and exact continuation while the official client owns the session; otherwise git only
- User gate: none
- Effort: high — runtime send path, writer exclusion and delivery state
- Done when: every checklist box is checked with file:line in `docs/evidence/r2b/README.md`, checks pass, and the Verify steps are recorded.

## R2C

**Slash commands and inline cards.** Own the command catalog, typed action dispatch and composer menu using R2B's composer and the R1 projections.

- [ ] Add a keyboard-filterable `/` menu with descriptions, argument validation, literal behavior, capability reasons and native/handoff labels. The runtime checks scope for all selections. A local card opens while a turn runs and stays local to the transcript.
- [ ] Reuse R1 projections for `/usage`, `/context`, `/agents`, `/files`, `/diff`, `/tasks`, `/status` and `/help`. Link to exact evidence and secondary Views. Wire `/resume` to current-project and All projects scopes. Make `/clear` open another fresh tab and leave existing work accessible.
- [ ] Register `/model`, `/effort`, `/fast`, `/login`, `/logout`, `/profile`, `/codex` and `/stop`. Give each command an explicit unavailable reason until its implementation phase supplies a verified handler. Track any remaining commands in the [catalog](../16-slash-commands.md).
- [ ] Include verified native passthrough, commands and skills advertised by the session. Resolve collisions with local names, retain draft and scope during a user-invoked official terminal handoff, and record an unsupported daily native action as a parity gap. Enable `/compact` only when command and reset evidence are verified.

**Verify.** Drive the menu and cards with `--script` and inspect `--tree` after opening Usage, Context, Agents, Files, Diff and Tasks in one running session. Include bad arguments, literal text, a native command collision, an unavailable command, and `/clear` plus return to the prior draft. Exercise an authorized verified native command and confirm its effect in the appropriate scope.

**Codex work order.**
- Branch and worktree: `r2/phase-c` · `../agent-lens-wt-r2c`
- Depends on: R2B merged (composer), R1 projections
- Owns: the command catalog, typed action dispatch and the composer `/` menu; must not edit: the R2B send path
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: one authorized verified native command in a disposable session; otherwise git only
- User gate: none
- Effort: medium — UI and dispatch over existing projections
- Done when: every checklist box is checked with file:line in `docs/evidence/r2c/README.md`, checks pass, and the Verify steps are recorded.

## R2D1

**Transcript and usage reconciliation.** Own the common reducer integration, shared transcript and turn-level ledger handoff after R2B provides live frames and acknowledgments.

- [ ] Overlay provisional stream rows with durable transcript and rollout evidence. Match exact provider session, lane, response/tool identities or a separately justified unique match. Keep mismatched and unresolved evidence distinct, including branches and late child results. Preserve stable row anchors across append and rewrite.
- [ ] Carry over the unmerged `reconcileTurnUsage` work as a real reducer-to-ledger integration. Match the exact recorded turn ID in the owning profile, session and lane. A live terminal-result total replaces matching partial recorded usage. A terminal durable total then supersedes the live result. Replace the one contribution to the displayed turn and aggregates at each boundary.
- [ ] Deduplicate repeated terminal results and copied response blocks. Keep unmatched or unresolved usage attributed only where its identity supports it. Preserve provenance and incomplete counts through appends, rewrites and replays. Handle quota windows independently of turn-token reconciliation.
- [ ] Render readable prompt/reply rows, folded provider-visible reasoning, compact tools/results and a bounded redacted full view. Show recorded Edit/Write patches with completeness and application state. Preserve long-list virtualization, focus, selection and scroll, following the newest row only at the bottom.
- [ ] Project a structured to-do checklist only on verified evidence. Claude Code 2.1.330 produced no supported to-do shape in the prior probe, so `/tasks` shows observed background work for that coverage. Carry parent links, Files and run signals through the existing [session model](../04-session-model.md).

**Verify.** Replay interleaved stdout and file tail with a late tool/child result, reused response/block IDs in another scope, and a rewritten source generation. Exercise partial recorded → live terminal → duplicate live terminal → durable terminal usage plus unmatched and unresolved turns. Check one ledger contribution per eligible usage scope, independent limits, one visible row per verified result and stable anchors as provisional rows resolve. Inspect the long and narrow transcript fixtures and compare totals against the input records.

**Codex work order.**
- Branch and worktree: `r2/phase-d1` · `../agent-lens-wt-r2d1`
- Depends on: R2B merged (live frames and acknowledgments)
- Owns: the common reducer integration, shared transcript and turn-level ledger handoff; must not edit: the send path, `features/chat` composer
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git only (replays use recorded fixtures)
- User gate: none
- Effort: high — reducer and ledger reconciliation across usage scopes
- Done when: every checklist box is checked with file:line in `docs/evidence/r2d1/README.md`, checks pass, and the Verify steps are recorded.

## R2D2

**Agent drill-down and conversation-scoped Codex.** Own nested transcript presentation and connected Codex actions after R2C and R2D1.

- [ ] Put a folded Claude agent or Codex run at the exact spawning row. Open its transcript as an in-chat popup with status, model, eligible files and tools, and recursive traversal of Claude and Codex descendants. Use shared transcript primitives, validate every child hop, retain a Back/breadcrumb path, and restore focus and scroll when dismissed.
- [ ] Represent pending, empty, unavailable and unresolved child evidence. Reconcile late links in place. Provide Open parent in the Timeline lane header and agent drill-down with exact target, multi-launch chooser, and stable highlight/focus.
- [ ] Use `/codex follow` to inspect the exact verified linked run from the current Claude conversation, including external `codex-first` launches. Offer `/codex start` through a verified official launch or an explicit scoped official handoff. Verify project, profile, launch provenance and exact thread before linking, and explain an unavailable in-app launch when evidence is missing.
- [ ] Keep the nested popup read-only and route to the separate [Agent map](../08-ui.md) for controls verified in [R2F](#r2f). For a pending approval, return to its actionable request in the owning conversation.

- [ ] Popup keyboard and approval rules: Escape closes an open menu inside the popup first, then the popup, and never interrupts the active turn while the popup is open. If an approval arrives for the conversation while the popup is open, show a non-modal "Approval waiting in chat" notice in the popup header with a button that closes the popup and focuses the approval card.
**Verify.** Drive root Claude → Claude child → nested Claude child, root Claude → marked Codex run → Codex child → deeper Codex descendant, and pending/unavailable routes. Check a long popup, late matched result, Back, Escape, keyboard and focus restoration. In an authorized disposable launcher flow compare the emitted marker and verified rollout before using Follow. Record the route and version if connected Start proves eligible. [Historical drill-down plan](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan/m2-agent-drilldown-plan.md)

**Codex work order.**
- Branch and worktree: `r2/phase-d2` · `../agent-lens-wt-r2d2`
- Depends on: R2C and R2D1 merged
- Owns: nested transcript popup and drill-down, plus the connected `/codex follow` and `/codex start` actions; must not edit: the reducer core, the approval store
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: the authorized disposable launcher flow that compares the emitted marker with the verified Codex rollout; otherwise git only
- User gate: none
- Effort: medium — UI-heavy, recursive traversal over existing evidence
- Split: step 1 = popup, child states, late links and Open parent (items 1, 2, 4 and the popup keyboard rule), step 2 = `/codex follow` and `/codex start` (item 3)
- Done when: every checklist box is checked with file:line in `docs/evidence/r2d2/README.md`, checks pass, and the Verify steps are recorded.

## R2E

**Keyboard, working status and model controls.** Own composer commands and current-status projection after R2B–D1.

- [ ] Implement composer Enter and Shift+Enter, menu-first Escape and eligible Interrupt turn, Shift+Tab mode cycling in context, Up/Down menu or boundary-aware history navigation, Ctrl+O fold controls, and `@` picker routing. Preserve native shortcuts, focus order, draft selection, screen-reader names and IME composition. Leading `!` uses a verified provider route or an explicit official handoff.
- [ ] Show active provider, profile, cwd/session, permission mode, working/waiting/idle state, elapsed time, reported turn tokens, effective model/effort/Fast, and pending request counts. Include context fill, capacity, 5h/7d limits and interrupt hint where supported; show missing/stale states and evidence.
- [ ] Support current verified model/effort defaults and per-run controls at the verified boundary. Distinguish requested, acknowledged and provider-reported effective values. Gate explicit Fast state changes on evidence and keep unavailable reasons. Use the related model and permission control requests, avoiding synthetic replies that only appear to acknowledge a change.
- [ ] Decode independent `five_hour` and `seven_day` entries in `rate_limit_info.unifiedWindows` from live `rate_limit_event` frames. Normalize utilization and epoch milliseconds, scope samples to owning profile/account, preserve eligible fallback windows and keep the R1 local refresh worker independent of the chat stream.

**Verify.** Script the keyboard sequence with a focused menu, multiline text, permission options and transcript folds. Manually check IME, screen reader, terminal handoff and high contrast. Replay two profiles with reset, missing and malformed windows, then use a disposable CLI session for versioned permission cycle, model/effort and Fast observations. Recheck independent refresh behavior against [R1D](r1-implementation.md#r1d).

**Codex work order.**
- Branch and worktree: `r2/phase-e` · `../agent-lens-wt-r2e`
- Depends on: R2B, R2C and R2D1 merged
- Owns: composer keyboard handling, the working-status projection and model/effort/Fast controls, plus `rate_limit_event` decoding; must not edit: the R1 limit refresh worker
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: disposable CLI session for permission cycle, model/effort and Fast observations; manual IME, screen reader and high contrast checks stay with the user
- User gate: none
- Effort: high — control requests, rate-limit decoding and accessibility-sensitive input
- Done when: every checklist box is checked with file:line in `docs/evidence/r2e/README.md`, checks pass, and the Verify steps are recorded.

## R2F

**Approvals, user input and scoped Stop.** Own the live request store and control route presentation after R2A requalifies the route and R2B/C provide ownership and actions.

- [ ] Use verified Claude stdio approval transport with `--permission-prompt-tool stdio` and native `can_use_tool`. Bind pending request, original input/proposal revision, tool invocation, profile, owner epoch and turn to one decision. Preserve native allow/deny rules, hooks and Auto. Send the immutable original input on a verified Allow.
- [ ] Show inline cards and bounded proposals with supported options, including separate plan review and questions only where verified. Gate persistent-rule suggestions and other unverified choices. Withhold Allow when Private display hides material proposal content. Revalidate policy and freshness on click and use the verified deny/close path for timeout, owner change and other unsafe states.
- [ ] Distinguish Interrupt turn, Stop agent, and Stop session in Chat, `/stop`, Tasks and Agent map. Match child/task ID, spawning call and live owner before Stop, and validate foreground or registered background routes independently. Keep ordinary external or ambiguous sessions under observation with reason.
- [ ] Show Stopping on eligible submission, then wait for the matching terminal evidence. Preserve normal completion if it wins the race and keep observing after timeout or unconfirmed delivery.

**Verify.** In an authorized disposable repo, allow and deny real harmless tool calls and verify only the chosen call receives the decision. Replay stale, duplicate, superseded, unsupported, channel-loss and timeout requests. Verify turn interrupt. Stop one eligible target while its parent and sibling stay live if the official route is proven. Record exact blockers for child/task or registered background scope where the route is missing.

**Codex work order.**
- Branch and worktree: `r2/phase-f` · `../agent-lens-wt-r2f`
- Depends on: R2A requalified, R2B and R2C merged
- Owns: the live request store, approval cards and Stop route presentation; must not edit: the R2A transport entrypoint outside the approval bridge
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: real harmless allow/deny tool calls and the Stop checks in an authorized disposable repo
- User gate: user approves the disposable repo and the harmless tool calls before the live approval and Stop run
- Effort: high — approvals, ownership binding and process Stop
- Done when: every checklist box is checked with file:line in `docs/evidence/r2f/README.md`, checks pass, and the Verify steps are recorded.

## R2G

**Attachments and mentions.** Own selection, validation and provider encoding using R2B/E's composer and input handling.

- [ ] Add native file picker and drop, explicit range selection from the desktop's file viewer or a user-mediated editor handoff, image paste, and scoped `@` picker. Show chips identifying reference vs included content and retain explicit user intent through send/queue.
- [ ] Use runtime-issued IDs, approved roots and canonical path checks, excluded files and types, verified MIME/signature, and bounded total size. Revalidate at delivery and pause on changed/missing inputs.
- [ ] Encode references and attachments only through verified provider interfaces. Offer a clear supported fallback with user control when the original format is unavailable. Keep app attachment bytes in memory, with redacted diagnostics and no automatic reading of an external editor's selection.

**Verify.** In disposable scope, send a reference, explicit selection and pasted screenshot on each verified route, checking the provider received the intended type and contents. Exercise a deleted file, escaped path, malformed image, size limit, unsupported payload and `@` keyboard focus. Keep the draft on each failed delivery.

**Codex work order.**
- Branch and worktree: `r2/phase-g` · `../agent-lens-wt-r2g`
- Depends on: R2B and R2E merged
- Owns: attachment selection, validation and provider encoding; must not edit: the queue and the R2F request store
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: sending a reference, selection and pasted screenshot on each verified live route in disposable scope
- User gate: none
- Effort: medium — validation and encoding over verified interfaces
- Done when: every checklist box is checked with file:line in `docs/evidence/r2g/README.md`, checks pass, and the Verify steps are recorded.

## R2H

**Ordered queue.** Own queued items, delivery and editor affordances after R2B/F/G supply send, intervention and attachment checks.

- [ ] Queue editable FIFO draft items with original owner, profile, cwd, model/effort, attachment IDs and background intent. Expose edit, remove and resume. Serialize send with one writer and deliver only at a confirmed eligible turn boundary.
- [ ] Revalidate environment, trust, account, attachments and ownership immediately before delivery. Pause on failure, interrupt, pending intervention or ambiguous delivery. Separate live steering from queuing and expose steering only on a proven interface.
- [ ] Maintain enough minimal status to show uncertain delivery after restart where supported. Keep message and attachment content memory-only under the current design. Recovery requires an explicit decision after checking confirmation/history.

**Verify.** Queue two drafts on a running turn, edit or remove an item, and compare delivery order with acknowledgment and completion evidence. Replay duplicate confirmations, lost ownership, profile switch and completion vs interrupt. Verify there is no auto-redelivery on uncertain state.

**Codex work order.**
- Branch and worktree: `r2/phase-h` · `../agent-lens-wt-r2h`
- Depends on: R2B, R2F and R2G merged
- Owns: queued items, delivery and editor affordances; must not edit: the R2F request store and the attachment encoder
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git only (queue behavior replays against fixtures); an optional disposable turn for the ordering check
- User gate: none
- Effort: high — delivery ordering, revalidation and restart recovery
- Done when: every checklist box is checked with file:line in `docs/evidence/r2h/README.md`, checks pass, and the Verify steps are recorded.

## R2I

**Background work.** Own runtime tracking, visibility and attention/completion delivery after R2D2/F/H provide stable launch targets, live requests and writer ordering.

- [ ] Bind Run in background to an eligible pending turn, task or linked Codex run with verified owner and stable work identity. Keep existing writer ordering. Use a verified provider task or explicit fresh/child session for concurrent work.
- [ ] Hide background items from main chat at first. Provide per-item and session Show in main chat, restoring existing rows at their original turns/launches. Keep the background transcript, Files, Usage, pending decisions, Agent map and exact control routes reachable.
- [ ] Persist only safe visibility and minimal verified notification metadata. Continue owned work across tab or view changes. On app restart, rediscover prior work and restore only separately proven control. Apply one notification per confirmed completion, and link attention to the exact live request.

**Verify.** Background a turn and supported child/task, switch tabs, reveal one item and open a pending decision. Replay completion evidence and confirm a single notice with the exact destination. Check cold restart, natural exit vs Stop, no unrelated cancellation, and visibility restoration.

**Codex work order.**
- Branch and worktree: `r2/phase-i` · `../agent-lens-wt-r2i`
- Depends on: R2D2, R2F and R2H merged
- Owns: background work tracking, visibility and attention/completion notifications; must not edit: the queue and the approval store
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: cold restart and native-exit versus Stop checks on a real disposable session
- User gate: none
- Effort: high — process tracking, notifications and restart rediscovery
- Done when: every checklist box is checked with file:line in `docs/evidence/r2i/README.md`, checks pass, and the Verify steps are recorded.

## R2J

**Accounts and daily-flow acceptance.** Own official Claude auth integration and the final cross-provider observation pass after R2A–I.

- [ ] Verify `claude auth status --json` and read-only `codex login status` output and exit behavior using disposable signed-in and signed-out homes. Project allowlisted status, verified mode and check time. Gate any optional Accounts-only identity field on direct, verified official status evidence. Preserve Unknown/External configuration coverage as appropriate. Keep Codex login/logout controls scheduled for R3D.
- [ ] Expose Claude login/logout through the official terminal flow and explicit saved-profile switching. Apply `CLAUDE_CONFIG_DIR` to the scoped process environment. Prevent conflicting logout during live work. Keep token/device data and credentials in provider flows.
- [ ] Verify immediate active-profile selection for new work and profile-scoped limits/model defaults. Existing sessions and queued drafts retain their owner. Account changes invalidate affected capability, model and limit samples and gate queued delivery until revalidated.
- [ ] Run R1's manual carryovers and the [daily-flow matrix](../15-milestones.md) on a clean desktop app data directory. Include exact Continue from terminal history, Claude Docs/artifact skills, native settings and permissions, drill-down, attachments, queue, focus, long transcripts, Background tasks and projected usage. Carry package and release gates into R4.

**Verify.** Use two authorized disposable homes per provider to exercise status isolation and Claude official sign-in/out, active switch during a turn, rechecking after account change and Unknown with an unverified output. Record binary/version, OS, app build and the outcome of each daily-flow case. Keep any essential unsupported operation open with a concrete reproduction and the supported observation or official handoff path.

**Codex work order.**
- Branch and worktree: `r2/phase-j` · `../agent-lens-wt-r2j`
- Depends on: R2A–R2I merged
- Owns: official Claude auth integration, saved-profile switching and the daily-flow acceptance evidence; must not edit: provider transport internals
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: official Claude sign-in/out, `claude auth status --json` and `codex login status` on two disposable homes per provider, plus the daily-flow matrix on a clean app data directory
- User gate: user performs the interactive official sign-in and sign-out and approves the disposable homes
- Effort: high — auth, accounts and profile switching
- Split: step 1 = status projection and profile switching (items 1–3), step 2 = acceptance harness and daily-flow evidence (item 4)
- Done when: every checklist box is checked with file:line in `docs/evidence/r2j/README.md`, checks pass, and the Verify steps are recorded.
