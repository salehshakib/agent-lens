# 1. Goal and scope

[Plan index](README.md) · [2 →](02-claude-code-data.md)

**Agent Lens** is a standalone native Rust desktop manager for coding agents. It combines a Claude Code-style daily chat workflow with a local record of what Claude Code and Codex do across projects, terminals, and conversations. Claude Code and Codex are the first two adapters behind one normalized event model. Gemini CLI follows through the same adapter contract. Windows 11 x64 is the primary development target. The release plan also covers macOS and Linux. [Architecture](07-architecture.md) · [Desktop releases](13-tech-stack.md#packaging-and-update)

## Why we moved off the VS Code extension

The original extension proved that local agent history, cross-agent nesting, and chat could share one interface. A standalone app makes that interface available across all projects and editors, with its own window, keyboard controls, settings, and process lifecycle. OpenCode (Rune) is the reference for a GPU-rendered Rust desktop shell and a development loop that can inspect and exercise the UI headlessly. The provider protocols and workflows carry forward. [Migration plan](migration.md)

## Daily workflow

- Open into **Chat**, with one tab per conversation and an **All projects** sidebar grouped into Live, Today and Earlier. Start a conversation in an approved project or use `/resume` to find an exact recorded session and continue it if the app can establish ownership. Keep other tabs, scroll positions and drafts available. [UI](08-ui.md) · [Chat](09-chat.md)
- Type `/` to open inline cards for Usage, Context, Agents, Files, Diff, Tasks, Status, Accounts, and supported controls. Keep command discovery, operating state, keyboard behavior and the composer status line in the conversation. Open detailed Timeline, Agent map, Files, Usage or Background tasks when a card needs more room. [Slash commands](16-slash-commands.md)
- See eligible messages, tool calls and results, historical diffs, thinking summaries where recorded, files read or changed, background work and nested agents. Open the exact source row or approved file and follow a verified Claude-to-Codex launch and its descendants from the same conversation. Use the Claude-style Agent map and **Stop agent** for any exact target with a verified control route. [Agents and Files](05-subagents-and-files.md) · [Chat controls](17-chat-runtime.md)
- Handle approvals and supported user input, choose model/effort, provide attachments, queue messages, and run work in the background with per-item and per-session visibility. Full eligible content with secrets masked is the default. The native file viewer supports explicit file-range selection. External editor selections can be pasted explicitly with optional path/range. [Chat](09-chat.md) · [Models](11-models.md) · [Privacy](14-security.md)
- See Claude and Codex tokens, context fill, and account limits, including reset time and freshness. Usage contains no cost or USD. The local Claude `claude -p "/usage"` route runs without a model turn using native argv, and chat collects eligible `rate_limit_event` windows independently. [Usage and limits](06-usage-and-limits.md)
- Sign in, sign out, check state, and switch saved isolated Claude and Codex profiles using official CLI flows. Everyone signs into their own accounts. Enable full Codex start/resume, model/effort, chat and exact-target Stop as their verified routes land. **Full access** is the Codex default for approved local projects, with **Workspace write** available per run. [Accounts and profiles](12-accounts.md) · [Codex controls](10-codex-controls.md)

## Scope boundaries

In passive mode the app reads only approved local evidence and can browse recorded sessions even when a CLI is missing. Connecting a process, approving a project, and authorizing provider login are explicit local actions. The official tools execute their own work and handle credentials. An externally managed session stays view-only wherever a requested capability lacks evidence. Session files and launcher markers can support observation and attribution. Control additionally requires verified live identity, scope and authority.

The plan covers native desktop installation and updates. The [open decisions](open-decisions.md) cover the production GUI framework, repository path, status of the existing extension, browser distribution and other product choices. The [feature-parity matrix](feature-parity.md) tracks where extension behavior and unfinished work land.
