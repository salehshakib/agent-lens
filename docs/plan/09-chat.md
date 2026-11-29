# 9. Chat-first conversations

[← 8](08-ui.md) · [Plan index](README.md) · [10 →](10-codex-controls.md)

Chat is the main screen of the native Agent Lens window. Open a conversation tab, type a prompt, and keep working in the conversation. R2 supports Claude Code through the user’s installed official CLI and saved profile. R2 also brings conversation-scoped Codex launch and follow into Chat. Independent Codex control and supported chat routes arrive in R3 through the same composer and transcript contract. The [runtime design](17-chat-runtime.md) records ownership, approvals, and the capability proof that precedes chat implementation. [R2 implementation](implementation/r2-implementation.md) · [Codex controls](10-codex-controls.md)

## Open a conversation

- **New chat** opens a tab with the composer focused. Use the current approved local project and active provider/profile when they resolve unambiguously. Offer an inline picker otherwise. A new tab starts as a draft and takes the resulting session identity after the CLI confirms it.
- **One tab, one conversation.** Choosing a session reveals its existing tab or opens a new one. Each tab keeps its draft, queue, expansion state, and scroll position. Closing or switching tabs leaves ownership with the runtime, so reopening a live conversation restores its transcript and state. Existing tabs stay bound to their project, provider, and profile. App exit follows the owned channel shutdown policy. [Architecture](07-architecture.md) · [Ownership and resume](17-chat-runtime.md#ownership-and-resume)
- **`/resume`** is the primary way to find and continue a conversation. It opens an inline history picker for compatible local main sessions from Agent Lens, the official Claude panel, and the terminal. Start with the current project and offer **All projects**. A sidebar row’s **Continue** action opens the same conversation directly. The runtime resolves the exact session ID, owning profile, and recorded project or worktree. If the path is missing, the project lacks approval, the profile is unavailable, or another client still owns the session, show the specific reason and preserve the draft. Offer the official owning surface or a fresh conversation as an explicit action. [Command catalog](16-slash-commands.md) · [Ownership and resume](17-chat-runtime.md#ownership-and-resume)
- The **All projects** sidebar tree is a secondary way to browse and reopen sessions. The chat header’s **Views** menu opens Timeline, Agent map, Files, Usage, and Background tasks. Read-only sessions open the same transcript. Their composer explains why sending is unavailable and shows an eligible continuation action when available. [Navigation and secondary views](08-ui.md)

~~~text
dashboard / Fix export flow           Claude Code · Personal · Owned [Views]

You
Fix the export flow and verify the download.

Claude
I’ll check how the export response is built.

▸ Read src/export.ts · Done
▾ Edit src/export.ts · Applied
  − return response.body
  + return response.blob()
▸ Todos · 1 of 2 complete
▸ Codex · Verify exports · Running                             [Open run]

Working… (Esc to interrupt) · 1m 07s · 820 output tokens     [Interrupt]
┌────────────────────────────────────────────────────────────────────────┐
│ @src/export.ts                                                        │
│ Include the download error path as well.                              │
└────────────────────────────────────────────────────────────────────────┘
[Attach] [Commands] [Run in background]                     [Queue message]
Opus · High effort · Context 26% · 5h 62% used · 7d 39% used
[Permission mode: Auto] · 1 queued
~~~

## Read the transcript

- **Conversation.** Show user messages, assistant text as it streams, and final responses inline in order. Optional provider-visible thinking summaries fold by default. Drop signatures, encrypted payloads, and internal reasoning. Update provisional rows in place as a block or final response arrives. Reconcile duplicate prompt, message, tool, task, and usage events against verified recorded identities. Keep stable anchors and make uncertainty visible when the stream and durable history cannot be joined. [Reconciliation](04-session-model.md#live-and-recorded-reconciliation)
- **Tools and edits.** Put a call and its result in one folded card with its tool name, safe target, and outcome. Expand for sanitized arguments and output, including duration and exit code when available. For Edit and Write, add a compact inline diff from recorded evidence with a full diff action when available. Label proposed, applied, failed, and unknown changes accurately. For a Write without a recorded prior version, show the available file evidence and explain that the previous content is unavailable. [File evidence](05-subagents-and-files.md) · [Content projection](14-security.md)
- **Todos.** Render recognized to-do or task-list updates as an inline checklist with individual item status and completed count. Update the same checklist as items change. Keep it near the latest related activity and make it available in detailed history and `/tasks`. Require a verified provider tool and payload shape before rendering individual to-dos. The prior Claude probe did not produce one. Keep observed background execution status available in `/tasks` and attached to the corresponding run. [Historical to-do coverage](cli-evidence.md)
- **Delegation.** Fold subagents, delegated shell tasks, and verified linked Codex runs into cards where they started. Show the provider, safe display name, status, recent activity, and **Open run** action where eligible. Open the verified child transcript in a popup over the current conversation. Keep the folded launch evidence and secondary actions anchored to the spawning call. Missing links or child history get an explicit state. [Delegation evidence](05-subagents-and-files.md) · [Codex controls](10-codex-controls.md)
- **Reading and focus.** Page long outputs and histories as needed. Auto-follow near the bottom. While the user reads earlier messages, keep their place and show **Jump to latest** with a count. Use keyboard-accessible card controls and visible focus. Announce meaningful state changes without reading every delta or timer tick. Keep full eligible text and recorded diffs accessible after redaction. [Session view behavior](08-ui.md)

## Inspect nested agents

Selecting a verified delegation in Chat opens one read-only native modal over the conversation. Opening a descendant replaces the modal body and extends the breadcrumb. The parent conversation stays mounted with its draft, active turn, viewport and approvals. Use a fixed header with **Back**, a labeled breadcrumb and **Close agent view** above a scrollable body. Size up to 960 logical pixels wide and 85% of content height as an initial layout target. At narrow widths, let it fill the content with a small margin. [Historical drill-down plan](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan/m2-agent-drilldown-plan.md) · [Historical verification and limits](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan/m2-agent-drilldown-report.md)

- Bind the selection to an opaque, revision-checked launch edge and its exact session, lane and applicable turn. Filter eligible rows to that scope before paging. A linked Codex resume opens the exact turn for the launching Bash card. Each verified Claude or Codex child gets its own block at its own spawn evidence, including grandchildren. Use bounded page and output expansion and retain a stable scope during appends.
- Show eligible prompts, commentary, agent messages, tools and their paired input/output, status, and the recorded final in source order. Identify stdout and stderr when recorded independently. Label capture gaps and missing final results. Distinguish retained older data from unread activity. Keep **Open transcript**, **Files**, **Agent map**, and **Launch evidence** actions bound to their actual scope and access. The Agent map can expose verified target controls after navigation.
- Focus the agent heading when opening and keep Tab inside the modal. **Back** restores the parent's exact child launch block, its fold state, scroll anchor and focus. The first-level Back and the root breadcrumb close the modal. Other ancestor selections restore the state at that depth. If the origin is unavailable, focus the ancestor heading and explain the changed evidence. Close, Escape and eligible backdrop clicks return focus to the original delegation block. Escape dismisses an inner menu first. Turn interruption remains available from Chat after dismissal.
- Follow only while the reader is near the bottom. Preserve focus, folds, viewport and unread count per level as live updates arrive. Announce meaningful changes such as the transcript becoming available or work finishing. On a deep path, keep root, current location and Back visible and provide a menu for middle crumbs. If a main-conversation approval arrives while the popup is open, show **Approval waiting in chat** with an action that closes the popup and focuses the request.

| Evidence | Popup behavior |
| --- | --- |
| Verified edge with readable activity | Open the scoped transcript and show the evidence-backed lifecycle state. |
| Verified edge with delayed or missing history | Keep the spawning block stable. Show **Waiting for transcript** when an eligible read is pending, **Transcript unavailable** when unavailable, or the appropriate empty state for an eligible but empty scope. |
| Unresolved, conflicting or ambiguous edge | Show **Launch unresolved** and the safe reason. Independently observed history remains discoverable in its own scope. |
| Source removal, revocation or private display | Discard stale content and paging grants. Show **Source unavailable** or **Activity hidden in private display** and retain the safe Back and Close actions. |
| Partial or truncated capture | Label the gap at its row. Offer **Load earlier activity** or **Show more output** only for eligible retained data. |

## Compose, interrupt, and review

- **Send or queue.** Keep a multiline draft and attachment chips in the composer. Send adds a pending user row and turns it into the confirmed prompt on acknowledgment or a unique transcript match. Keep failed and unconfirmed messages visible with recovery actions. While a turn runs, **Queue message** adds a local draft that the user can edit or remove. Send queued drafts in order at confirmed eligible turn boundaries, with each draft's owning session, project, profile, settings, attachments and visibility choice bound at queue time. Pause the queue on interruption, errors, pending intervention, stale attachments, account or ownership changes, or uncertain delivery. Show the pending item and support explicit resume or retry after revalidation. Live steering is a separate verified capability. [Send and recovery](17-chat-runtime.md#ownership-and-resume)
- **Attachments.** Offer project files, explicit file text selection, and image paste or screenshot selection through native inputs. In the read-only file preview, **Attach selection** captures the chosen range and labels its project-relative path and line range. The user can paste an external editor selection as explicit excerpt text and optionally label its path/range. Treat that label as display metadata. Automatic capture of another app’s active selection requires a separate integration. Show removable chips that distinguish a reference from included text or image bytes. Validate canonical project access, sensitive locations, type and signature, size and adapter support when creating a chip and again before Send or Queue delivery. Keep bytes out of app logs and persistent draft storage. If a file changes or disappears, preserve the draft and show the affected chip. Use native mentions or typed attachments where supported. Otherwise offer a validated reference or explicit inclusion of a selected excerpt. [File inspection](05-subagents-and-files.md#files-view) · [Security and privacy](14-security.md)
- **Working status.** While the turn runs show **Working… (Esc to interrupt)** beside elapsed time and the available token count, labeled with its scope. For example, show recorded output tokens for the current turn or show **Tokens pending** until they arrive. Where interruption is unavailable, show the action’s reason and omit its keyboard hint. When a request is pending, show **Waiting for approval** or **Waiting for input** and link to its card.
- **Approval and input.** Show an inline card with the proposed tool, affected files or bounded argument or diff preview, and the decisions the provider supports. Plan review and user questions get their own card and input controls when verified. Bind each action to its live request, including the version of the proposal on screen, so reopening or clicking twice cannot submit another decision. Pending requests for background work are reachable from **Background tasks** and its notification. [Runtime approval checks](17-chat-runtime.md#phase-a-permission-and-control-verification)
- **Interrupt, Stop, and background work.** Interrupt ends the active turn through the verified channel while preserving its conversation. **Stop agent** targets the selected child. **Stop session** targets the owned worker or a verified registered background session. For **Run in background**, attach the requested visibility and execution scope before launch and reconcile it with the confirmed work ID. Preserve one writer per session. Concurrent work requires a verified provider task or a separate eligible session. Work hidden from chat stays accessible in its own background transcript with attention notifications. A foreground delegation folds at its launch. Enabling **Show in main chat** for hidden work also places it there. A completion notification opens the exact work once its outcome is confirmed. [Visibility controls](08-ui.md#background-tasks) · [Targeted Stop](17-chat-runtime.md#targeted-claude-stop)

## Commands and shortcuts

Typing `/` as the first non-whitespace character opens the command picker with descriptions and arguments. Submitting a command that opens a tool surface places its card directly in the chat. For example, `/model` can show verified options and the effective model, while `/usage` can show the bound profile’s latest limits. A card can show current data, collect input, or explain an unsupported action. Escape dismisses the picker and preserves the draft. The catalog combines Agent Lens actions with supported CLI commands and skills for the current project. [Command catalog and inline cards](16-slash-commands.md)

| Key | Action in chat |
| --- | --- |
| Enter | Select the active picker entry, or send or queue from the composer. While an input method composes text, Enter commits that text. |
| Shift+Enter | Insert a newline in the composer. |
| Esc | Close the open dialog or menu first. Otherwise interrupt the active turn when the composer has focus and the route is verified. |
| Shift+Tab | Cycle available permission modes from the eligible composer state when supported and show the resulting mode. Preserve ordinary backward focus movement elsewhere and provide an accessible permission picker. |
| Up / Down | Navigate open suggestions first. From an eligible composer boundary, recall prompt history without losing the unsent draft. Preserve ordinary caret navigation within multiline drafts. |
| Ctrl+O | Toggle the eligible folded transcript rows while Chat has focus and offer a visible transcript action. Scope the shortcut to the conversation so native file dialogs and other surfaces keep their own bindings. |
| `!` at the start of a draft | Enter shell input mode only when the adapter has a verified native route. Show a clear shell indicator and require Send. The result appears inline with native permissions and exit status. |
| `@` | Open the workspace file picker at an eligible mention position. Search safely within the workspace and insert a reference or supported native mention. |

[Claude interactive shortcuts](https://code.claude.com/docs/en/interactive-mode)

## Composer status

Keep **model · effort · context percent · 5h limit · 7d limit** in view. The model and effort reflect the confirmed effective values for this conversation or turn. Show the active permission mode and queued count beside this line or below it when space is tight. Context comes from a verified structured source for this session, such as the Claude status-line relay. Label any last-request estimate and its age. Show a reason when capacity or other data is unavailable. Usage uses recorded counts and keeps cache and reasoning breakdowns from double counting. [Model and effort](11-models.md) · [Context and limits](06-usage-and-limits.md)

Read Claude limits directly from live `rate_limit_event` records. The observed stream stores `five_hour` and `seven_day` under `rate_limit_info.unifiedWindows`. Each window has `utilization` from 0 to 1 and `resetsAt` as epoch seconds. Normalize to percent used and the runtime’s epoch milliseconds. Share validated decoding and the normalized limit store with the independent local `/usage` refresh. Bind each stream sample to the channel’s profile and account generation and merge each window independently. Show reset time and sample age on demand. Missing or malformed windows keep their last known eligible sample with its age, or show **Unavailable**. [Stream evidence](17-chat-runtime.md#what-the-cli-and-sdk-expose) · [Usage and limits](06-usage-and-limits.md)

---

[← 8](08-ui.md) · [Plan index](README.md) · [10 →](10-codex-controls.md)
