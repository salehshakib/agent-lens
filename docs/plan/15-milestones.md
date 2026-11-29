# 15. Milestones and verification

[← 14](14-security.md) · [Plan index](README.md) · [16 →](16-slash-commands.md)

The Rust milestones describe new desktop implementation. Use the [feature-parity matrix](feature-parity.md) to trace extension provenance and [open decisions](open-decisions.md) to resolve product choices before the affected work. Each linked implementation plan specifies a single worker's scope, prerequisites, and verification at phase granularity.

## R0 — Desktop foundation

Prove the Rune recommendation with an app-owned UI scenario and a platform process spike on Windows 11 x64. Validate a reproducible build, interactive text and selection, keyboard/IME and screen reader behavior, a virtualized transcript, and fixture PNG/tree/script capture. Exercise native startup and GPU fallback with error reporting. The platform spike checks argument fidelity, isolated environment and working directory, bounded stdio, cancellation and child cleanup. Establish local storage and a native porting baseline for macOS/Linux. Document candidate, dependency and platform gaps before locking the foundation. [R0 implementation](implementation/r0-implementation.md)

## R1 — Observe Claude Code and Codex

Deliver All projects with paged history, live resilient observation and shared historical transcript, Agent map, Files, Background tasks, and Usage. In a disposable project verify exact ancestry for a Claude subagent, a Codex child and a launcher-marker-linked Codex run including resumed turns. Verify Open parent, multi-launch choice and Back restore scroll, filters and focus. Exercise safe current-file opening, recorded diffs, full eligible redacted content and Private display.

Verify generation replacement, missed-watch recovery, returning roots, old-session appends and partial records. Confirm token deduplication, observed model/effort, context levels, independent profile-scoped limits and unavailable/reset states. Check a signed-in local Claude `/usage` refresh via argv without a model turn, and reversible consented relay chaining on a separate profile. Exercise Possible loop and Done without checks including docs-only edits, cross-agent checks and delayed results. Check default level thresholds and alert deduplication. Build the profile/status views with an honest Unknown state until read-only probes are verified. [R1 implementation](implementation/r1-implementation.md)

## R2 — Daily Claude Code chat

Deliver Chat as the primary surface. Start fresh and continue the exact recorded conversation with scoped ownership, drafts and read-only fallback. Verify Claude stream acknowledgments, exact row reconciliation, terminal usage once, and usage window freshness after transcript append/replay/rewrite. Verify supported native commands, official handoff, inline inspection cards, model/effort and supported Fast operations, keyboard status and parent navigation. Use nested popup drill-down for Claude and linked Codex descendants.

Use the verified native approval route for real Allow/Deny with stale response rejection. Check independent foreground interruption and eligible exact-target Stop without harming parent and sibling work. Exercise file/range and image attachments, mentions, queue ordering and explicit recovery after interruption or uncertainty. Reach pending background approvals from Tasks, toggle per-item and per-session visibility, and receive one completion notification. Verify official Claude login/logout and switching across two isolated homes, and read-only status for both providers where proven. Verify conversation-scoped Codex follow and recorded launcher evidence. Enable connected start when it proves scoped launch and rollout binding. Record missing routes and their explicit official handoffs before closing daily-flow acceptance. [R2 implementation](implementation/r2-implementation.md)

## R3 — Independent Codex control

Start and resume the exact Codex thread via official channels, under its owning profile with model and effort selection. Check Full access default, per-run Workspace write, actual applied settings for both transitions, background and writer contention. Exercise verified owned Stop and the exact dedicated external worker case on Windows, including shared/stale/ambiguous identities and denial, plus macOS/Linux equivalents where proven. Mark failed controls unavailable with a reason.

Validate native one-turn `exec`/`resume` observation first, then prove app-server stdio deltas, exact resume, approvals, interrupts and catalogs separately. Integrate eligible chat surfaces with the same composer, transcript and status. Verify official login/logout and saved profile switching with two isolated homes. Retest Claude and keep the route reasons current for both agents. [R3 implementation](implementation/r3-implementation.md)

## R4 — Desktop distribution

Use the native, signed Windows 11 x64 installer as the first public packaging target. Check clean-user install, launch, app settings and provider setup, update preserving state and ownership semantics, recovery after interrupted install, and uninstall preserving provider homes. Exercise the designated macOS and Linux deliverables on real runners. Record tested OS, architecture, GPU and binary routes. Vet automatic updates by platform against the [release policy decision](open-decisions.md#d7--release-packaging-and-updates). [R4 implementation](implementation/r4-implementation.md)

## R5 — Gemini CLI and run statistics

Verify installed Gemini CLI source and profile semantics. Integrate discovery, parsing, watch, normalized messages, eligible tool/file evidence and usage through the same adapter registry and UI. Prove append/rewrite, disable/re-enable, and Claude/Codex regression coverage. Add optional Gemini capabilities once their CLI versions and scope are verified.

After R3 control outcomes are available, deliver Stats with day/project/session/profile/provider filters, accessible charts and drilldowns to sourced evidence. Backfill bounded tool and command failure counts, loop streaks, Done without checks outcomes, context crossings and stop/interrupt outcomes. Verify deduplication, unclassified/partial denominator treatment and generation invalidation. [R5 implementation](implementation/r5-implementation.md)

## Verification gates

- **Build and architecture.** Run formatter, checks/lints, workspace metadata inspection and the relevant target build once the project exists. Confirm the model has no UI dependency and validate feature boundaries. Record build profile/config and run a native smoke on release artifacts when relevant. Use existing fixtures and reproducible replay or development scenes. New test cases require user direction.
- **Replay.** Use bounded synthetic or scrubbed local fixtures and a deterministic clock. Exercise historical, inflight, stale, unsupported and unknown states. Include CRLF/BOM, split multibyte input, malformed and oversized records, ambiguous joins, stale approval and File actions, quick profile switches, and duplicate usage. Store only scrubbed outputs. Preview the same feature through headless PNG/tree/script and verify behavior on the native desktop.
- **Live CLI.** Use authorized disposable homes, repositories and sessions. Record OS, provider binary version, argv, capability result, ownership and scope. Confirm official provider behavior before enabling any control. Repeat manual steps that were pending in the extension instead of marking them verified by the Rust port. Keep live checks separate from deterministic runs. [Historical CLI record](m2-compatibility.md) · [Chat runtime](17-chat-runtime.md)
- **Native desktop.** Check keyboard, focus, screen reader, IME, theme, high contrast, reduced motion, narrow layouts, long-session scroll, clipboard, file selection, notifications and update shutdown. Validate Windows first, then platform differences on macOS and Linux. Measure startup, large histories and fallback polling against the [runtime budgets](07-architecture.md#parsing-merging-and-resource-budgets).

## Daily workflow parity scenarios

| Scenario | Expected outcome |
| --- | --- |
| New chat, resume, and competing writer | The same prompt/tool/result from stream and history appears once. Exact resume uses recorded cwd and profile, stays view-only when busy, then enables Continue after release. Other tabs preserve draft and anchor. |
| Local commands, skills, and official handoff | Type `/`, navigate with the keyboard, inspect inline cards, resolve input errors, and handle native name collisions. Observe bare `/compact` results. Exercise an advertised Claude Docs command and an artifact skill where present and supported. Native-only interaction has an explicit platform handoff. |
| Transcript and ancestry | Replay a tool pair, Edit and Write evidence, unavailable patch and any supported to-do updates. Check folded rows, Jump to latest, exact Open parent, nested agent popup flow and Back focus restoration. |
| Delegation and controls | Follow a verified `codex-first` start or resume marker and nested descendants. Allow and deny exact live requests, recheck native Claude configuration, and stop a verified child while the parent and sibling continue. |
| Inputs, queue, and background | Verify a file, selected file range and pasted screenshot, plus `@`, supported `!`, input history and multiline send. Confirm FIFO at acknowledged boundaries and pause on errors or interrupted/uncertain delivery. A hidden task stays reachable and reports completion once. |
| Status, settings, and profiles | Verify actual versus requested model/effort, independent window reset/freshness and unknown values. Compare local refresh and official auth status across two approved homes. Preserve existing conversation ownership through switching. |

## Pre-distribution checklist

- Review current provider terms and branding for the exact distributed workflow, user-installed official CLI use, and individual authentication. Record the outcome before publishing. [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) · [Using Codex with a ChatGPT plan](https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan)
- Verify installation, first run, profile setup, capability diagnostics and one normal workflow on each supported platform. Document CLI prerequisites, exact supported routes and scope limits. Keep setup and update artifacts available for the documented supported targets.
- Audit signed installer and update bytes, version metadata, icon, MIT license and third-party notices. Confirm exclusion of private fixture data, credentials, personal paths, development tooling and provider binaries. Stage and verify all artifacts before release. Check failed update and uninstall behavior against app state and provider home boundaries. [Packaging and update](13-tech-stack.md#packaging-and-update)
