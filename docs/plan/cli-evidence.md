# CLI evidence

Observed, agent-neutral facts about the Claude Code and Codex CLIs that the desktop runtime relies on. Each fact keeps the CLI version and platform where it was observed. Ported from the extension-era compatibility record and phase reports, which remain at tag [`extension-final`](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan). Related plans: [Claude Code data](02-claude-code-data.md), [Codex data](03-codex-data.md), [usage and limits](06-usage-and-limits.md), [chat runtime](17-chat-runtime.md).

Recheck this evidence when the installed CLI version, executable resolution, settings scope, profile or control transport changes. Gate on a minimum version (2.1.330), never exact equality.

## Claude Code

All entries: Claude Code 2.1.330, native Windows executable, observed 2026-11. Spawn the resolved `claude.exe` directly with an argument array (the cwd may contain spaces).

### Stream-json chat

- Flags: `-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --replay-user-messages`. Stdin stays open between turns. Unicode round-trips in deltas.
- A user envelope carries `uuid`, `session_id`, `parent_tool_use_id: null` and a message with string content. A new chat sends an empty `session_id` on the first input, then the confirmed session ID.
- `init` reappears before each turn. It reports the resolved model, permission mode, slash command names (55 to 90 depending on setup), skill names, terminal-only names, Fast status and reason, effort availability, ultrathink availability and the version. Capabilities seen: `interrupt_receipt_v1`, `msg_lifecycle_v1`, `get_usage_detached_v1`.
- The input UUID appears in queued, started and completed lifecycle frames and in the replay. Bind acknowledgments to the current input UUID and hold uncorrelated terminal results until the matching lifecycle completion.
- Per-turn usage arrives on the `result` frame (`input_tokens`, `output_tokens`, cache creation and read tokens).

### Sessions

- `--session-id <uuid>` allocates the requested ID. Closing the worker and using `--resume <id>` keeps the ID and prior context. Exact resume with `--model` and `--effort` reports the resolved model; effort is not echoed.
- Interactive terminal handoff form: `claude --resume <session-id>`.

### Control protocol

- Interrupt: `control_request` `{subtype:"interrupt"}` returns a matching `control_response` success and a `[Request interrupted by user]` user record. The worker may exit with code 1 once stdin closes after an interrupt.
- `set_permission_mode`: `mode: "plan"` or `acceptEdits` returns success with `response.mode`, then `system/status` with `permissionMode`. An invalid mode returns `error` with `error_code: "invalid_mode"` listing `acceptEdits, auto, bypassPermissions, default, dontAsk, plan`. No model call, works before the first turn. The app cycles only `default, acceptEdits, plan, auto` and shows only the mode the CLI reports.
- `set_model` (for example `sonnet`) resolves to the full model ID, reported by the next init and assistant frames, including on resumed sessions. Typing `/model haiku` as text yields a synthetic success while the next turn keeps the old model, so use the control request.
- No verified control subtype exists to stop a single agent or the whole session.

### Permission prompts

- Flags: `--permission-mode default --permission-prompt-tool stdio`, with `--setting-sources project` in the probe so user allow rules did not pre-approve. In real chats the user's settings, hooks and Auto decide first and only undecided calls reach the host.
- Request: stdout `{"type":"control_request","request_id","request":{"subtype":"can_use_tool","tool_name","display_name","input","description","permission_suggestions","blocked_path"?,"tool_use_id"}}`. The turn blocks until answered. `tool_use_id` equals the assistant `tool_use` block id, which binds the card to the tool row.
- Allow: `{"type":"control_response","response":{"subtype":"success","request_id","response":{"behavior":"allow","updatedInput":<original input>}}}`. Always send the original input unchanged.
- Deny: same envelope with `{"behavior":"deny","message":"<text>"}`. The model sees the message as the `tool_result`, continues, `is_error` false. Use deny for timeout, close, interrupt and owner change.
- Not verified: applying `permission_suggestions`, altering `updatedInput`, behavior on no answer, replies after an interrupt, duplicate or stale decisions, plan approval and user-input requests.
- An MCP-based prompt tool (`--permission-prompt-tool mcp__<server>__<tool>`) also works: allow applied the edit, deny or a delay past `MCP_TOOL_TIMEOUT` left it unchanged.

### Native commands and settings

- Slash commands are discovered from `init`. `/compact` emits compacting status, a compact boundary (one run: 48,036 pre-tokens, 6,556 post-tokens), a summary, replayed local output and a zero-turn result. Show before and after counts; the post-compaction count is the new context measurement.
- An advertised skill command (for example `/humanizer:humanizer`) sent with its original spelling and arguments runs as a normal model turn. Terminal-only names seen: `doctor`, `color`, `focus`, `reload-plugins`.
- `/effort high` live replays the command and returns a zero-turn acknowledgment. Effective effort is not exposed in this stream.
- Fast: init reported `off` with `extra_usage_disabled`; bare `/fast` returned an unavailable diagnostic.
- Limit hit: exhausted five-hour window emits synthetic assistant text then an error result carrying the reset time. Show one error row.
- `--setting-sources project,local` did not load a disposable `CLAUDE.md` marker. Production chat uses normal setting sources.
- No to-do tool (TodoWrite or TaskCreate family) is exposed in stream-json chat on 2.1.330, and no transcript contains one. Do not build a to-do projection. `/tasks` shows background tasks only. Recheck on a later CLI version.

### Usage

- `rate_limit_event` appears in the first turn of a session with five-hour and seven-day windows. Keep the latest eligible sample across turns, with a separate limits probe as fallback.
- `claude -p "/usage"` makes no model call and prints `Current session: N% used`. Run it through argv or PowerShell, not Git Bash, which rewrites `/usage` as a path.

## Codex

- No connected Codex launch evidence was captured in the extension era, so starting a Codex session from the app stays gated until verified. Exact observed Codex launches can be followed. Rollout and event facts live in [Codex data](03-codex-data.md) and [Codex controls](10-codex-controls.md).

## Shared

- Evidence scope: tied to the approved executable, project, profile and owned channel.
- Unverified areas: instruction loading precedence (user, project, local, managed), memory, hooks, plugins, ordinary MCP parity, split or oversized frames, leading `!`, thinking, attachments and background task controls.
