# Agent Lens desktop build plan

Agent Lens is planned as a standalone native Rust desktop manager for coding agents. It opens into a Claude Code-style conversation, with all projects in a sidebar and tools such as Usage, Context, Agents, Files, and Accounts available as slash-command cards. Claude Code and Codex connect through separate adapters to a shared session and event model. Windows 11 x64 is the primary development and verification target. macOS and Linux are part of the desktop release plan.

OpenCode (Rune) is the reference for native rendering, workspace organization, and headless UI verification. Rune is the recommended UI framework pending the [framework decision and R0 proof](open-decisions.md). The [migration plan](migration.md) records what carries over from the TypeScript extension and what happens to the remaining extension work.

## Product and technical design

1. [Goal and scope](01-goal-and-scope.md)
2. [Claude Code data sources and schema](02-claude-code-data.md)
3. [Codex data sources and schema](03-codex-data.md)
4. [Unified session model and live state](04-session-model.md)
5. [Subagents, delegation, and files](05-subagents-and-files.md)
6. [Usage, context, and limits](06-usage-and-limits.md)
7. [Architecture and file watching](07-architecture.md)
8. [Desktop UI](08-ui.md)
9. [Chat-first conversations](09-chat.md)
10. [Codex controls](10-codex-controls.md)
11. [Model and reasoning selection](11-models.md)
12. [Accounts and profiles](12-accounts.md)
13. [Tech stack, builds, and packaging](13-tech-stack.md)
14. [Security and privacy](14-security.md)
15. [Milestones and verification](15-milestones.md)
16. [Slash commands and inline cards](16-slash-commands.md)
17. [Chat runtime, ownership, and controls](17-chat-runtime.md)
18. [CLI evidence](cli-evidence.md)

## Implementation plans

| Milestone | Outcome |
| --- | --- |
| [R0 — Desktop foundation](implementation/r0-implementation.md) | Prove the native shell, build, fixture tooling, and Windows process boundary. |
| [R1 — Observe Claude Code and Codex](implementation/r1-implementation.md) | Browse all projects and follow sessions, agents, files, tokens, context, and limits. |
| [R2 — Daily Claude Code chat](implementation/r2-implementation.md) | Compose, resume, approve, interrupt, and organize work in Agent Lens. |
| [R3 — Independent Codex control](implementation/r3-implementation.md) | Start, resume, and control exact Codex runs through verified official routes. |
| [R4 — Desktop distribution](implementation/r4-implementation.md) | Package and verify installs and updates for supported desktop platforms. |
| [R5 — Gemini CLI and run statistics](implementation/r5-implementation.md) | Add Gemini CLI through the adapter contract, then deliver local run statistics. |

Each phase ends with a Codex work order block. Use the [Codex work order template](implementation/codex-work-order.md) when launching it.

[Gemini handover](handover-gemini.md) covers phase selection, verification, and the PR workflow.

## Migration and decisions

- [Feature-parity matrix](feature-parity.md) maps extension work and planned workflows to Rust phases.
- [Migration plan](migration.md) covers reuse, rewrites, and current TypeScript work.
- [Open decisions](open-decisions.md) records recommendations that need the user's decision.
- [Extension-era plans](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan) (M1, M2, drill-down plan and reports) live at the `extension-final` tag. Their still-needed CLI facts are in [CLI evidence](cli-evidence.md).
