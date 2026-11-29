# Migration from the TypeScript extension

[Plan index](README.md) · [Feature parity](feature-parity.md) · [Open decisions](open-decisions.md)

The desktop app starts from the product behavior and CLI evidence in extension baseline `21e5e80`. An implementation kickoff depends on the repository and extension-lifecycle decisions below. This work order changes the plan in the current Git worktree. No Cargo workspace is part of this change.

## Reuse

| Existing asset | How it carries forward |
| --- | --- |
| Provider knowledge | Use the active [Claude](02-claude-code-data.md), [Codex](03-codex-data.md), [usage](06-usage-and-limits.md) and [runtime](17-chat-runtime.md) contracts together with the [historical CLI observations](cli-evidence.md). Carry exact native command arguments, settings scope, stream control IDs, version gates, launcher evidence, local refresh semantics and known failure modes into the Rust adapters. |
| Normalized event and identity model | Translate the concepts in [session model](04-session-model.md) and [event architecture](07-architecture.md) into Rust types. Use the existing reducer, ancestry, liveness, redaction, token counting, signals and capability code as behavior reference. Preserve source sequencing, generation invalidation, ambiguity and the distinction between recorded attribution and control authority. |
| Fixtures and expected behavior | Start from [existing fixtures](../../test/fixtures) and scrubbed Markdown frames. Audit them for paths, identifiers and private content. Reuse current/legacy JSONL where suitable. Translate TypeScript-generated synthetic histories and replay sequences into portable fixture inputs where needed. Use the existing checks as behavior examples and recreate only the representative desktop scenarios needed by the phase verification. |
| Product design and assets | Reuse the Agent Lens name, approved icon and license where suitable, the chat workflow and evidence affordances, and the M1/M2 acceptance cases. Validate the icon and notices in the signed app package. |
| Original provider artifacts | Discover approved local histories in place using the same provider paths. Each configured home remains owned by its official CLI. Existing sessions, provider settings and login state stay with that home. An observation-only root may be re-added for history. |

## Rewrite and handoff

| Extension surface | Desktop replacement |
| --- | --- |
| TypeScript extension host, Node readers and webview messaging | In-process Rust runtime and provider adapters, explicit queues and supervised native process handles, sequenced native projections. Rewrite byte tail, generation handling, reducer and platform integrations against the same evidence contract. |
| Activity Bar, editor and webview panels, command palette, VS Code status bar | Native app window, All projects sidebar, conversation tabs and detail surfaces, slash menu and native application menus, composer status and notifications. |
| Workspace Trust, `agentLens.*` settings, URI and editor APIs | Explicit local project execution approval and Settings. Safe native file/diff previews, system Open/Reveal and official terminal setup with selected profile and cwd. Native file-range selection and manual pasted selection cover editor-selection intent. Automatic selection from whichever editor is active depended on the extension host. |
| Extension-local state | Start the app with its own preferences and index schema. Review and re-add known observation roots and saved profile paths manually for the first migration. Rebuild indexes from provider evidence. Evaluate an explicit import of nonsecret metadata only if requested after repo and extension disposition. |
| VSIX, editor install and publishing | Clean native package and installer checks, platform signing, provider setup and approved updates. Any separate extension maintenance release follows the lifecycle decision. [Desktop distribution](13-tech-stack.md#packaging-and-update) |

If the status-line relay is already installed, inspect its ownership before offering a new install. Reuse an already approved compatible source only after validating it. Otherwise preserve the prior config and have the user choose reversible handoff or uninstall then reinstall to avoid chaining the same relay twice.

## Current extension work

| Work | State and options |
| --- | --- |
| M1, M2 A–F, agent drill-down | The baseline contains these changes with the verification gaps recorded in the [extension-final tag](https://github.com/salehshakib/agent-lens/tree/extension-final/docs/plan). The original plans and reports are dropped from this tree and stay available at that tag. |
| Phase D follow-up | `m2/phase-d-codex-leftover` has unmerged commit `0eb3070b`. Keep it as a reference. Main's `reconcileUsage` helper is present and unwired to equivalent turn usage. Port the behavior of `reconcileTurnUsage` in [R2D1](implementation/r2-implementation.md#r2d1) as part of the actual reducer and ledger integration. Match the same lane and exact turn. Use a live result total in place of same-turn partial recorded usage. Prefer terminal recorded usage when available and deduplicate repeated observations. Reuse the other follow-up UX and transcript evidence as appropriate for the shared renderer. |
| Phase G attachments | The separate `m2/phase-g` worktree has uncommitted work. Leave it as found. The user can preserve it as a reference, authorize its owner to checkpoint or finish it for a maintenance release, or retire it after review. The desktop inputs belong to [R2G](implementation/r2-implementation.md#r2g) regardless of extension outcome. |
| Phases H/I/J and later extension work | The queue, background actions, auth and end-to-end acceptance plans move to the Rust milestones. Independent Codex control, Gemini and Stats retain their scope. Any remaining extension implementation depends on the maintenance decision. |

## Implementation sequence

1. Resolve framework evaluation, repository placement and extension lifecycle before scaffolding or relocating project files. Keep the baseline sources and fixtures available throughout.
2. Verify the native shell and process boundary in R0, then replay the extension's provider and observation behaviors in R1. Verify local paths, profile scopes, watcher fallback and performance on Windows 11 x64 before expanding the supported platform matrix.
3. Add R2 live chat in a controlled rollout, using only verified official routes. Re-run extension manual carryovers in the desktop app and preserve missing capability states with reasons.
4. Verify independent Codex control, packaging and later adapters in R3–R5. Evaluate compatibility after each provider/toolkit pin change against the documented fixture and live workflow. [Milestone plans](15-milestones.md)
