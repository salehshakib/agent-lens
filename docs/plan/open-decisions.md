# Open decisions

[Plan index](README.md) · [Architecture](07-architecture.md) · [Migration](migration.md)

The recommendations below guide the plan. D1–D3 were decided by the user on 2026-11-29; D4–D7 stay open pending the user's decision. The product name, native desktop direction, Windows 11 x64 priority, and existing agent workflows are already set.

| Decision | Status (2026-11-29) |
| --- | --- |
| D1 Desktop GUI framework | **Decided: Rune.** R0A still runs the proof; a hard blocker found there is reported back before switching. |
| D2 Repository layout | **Decided: same repo** (`salehshakib/agent-lens`), Cargo workspace alongside the TypeScript baseline. |
| D3 Extension lifecycle | **Decided: archive the extension.** No new extension feature work. Since 2026-12-31 (v0.2.0), `src/` holds only a small sidebar view of the Claude and Codex limits. Baseline tagged `extension-final` (`21e5e80`, v0.1.6). Phase G's uncommitted work is checkpointed, unmerged, at tag `archive/m2-phase-g` (former branch `m2/phase-g`) as a reference for [R2G](implementation/r2-implementation.md#r2g). |
| D4–D7 | Open |

## D1 — Desktop GUI framework

**Recommendation:** Prove Rune in R0 using the pinned local reference before adopting it for production. It supplies the native GPU shell, text/input primitives and headless workflow that motivated the switch. The inspected revision is pre-release and carries workspace dependency patches. Verify Windows build/distribution, scroll and text selection, IME, screen reader, GPU fallback and maintenance cost.

**Options:** Adopt Rune after the proof, or explicitly evaluate another native Rust GUI candidate against the same acceptance scenarios. Alternative toolkit fit is unverified. [Toolkit and build proposal](13-tech-stack.md#rendering-and-toolkit) · [R0A](implementation/r0-implementation.md#r0a)

## D2 — Repository layout

**Recommendation:** Keep `salehshakib/agent-lens` and initially place the Cargo workspace and desktop tiers alongside the TypeScript baseline. The product identity, issues, plans, evidence and fixtures are already there. Keep scripts and artifacts scoped while both build systems exist.

**Options:** Use the existing repo, or start a new desktop repo with links back to the baseline and with relevant fixtures and plans copied under their existing license. The answer affects where R0 scaffolds and where releases publish. [Migration](migration.md)

## D3 — Extension lifecycle

**Recommendation:** Preserve the extension at its current baseline for reference and declare it archived for active feature development once the Rust implementation starts. This keeps one feature roadmap and avoids duplicating R2's remaining work. Preserve access to its sources and usable snapshots, including its CLI evidence.

**Options:** Archive the extension, or keep a maintenance line for fixes and explicitly selected work. Decide separately whether to preserve, checkpoint, finish, or retire Phase G and whether to retain the unmerged Phase D branch as a reference after its behavior ports. The existing worktrees do not change as part of this decision document. [Current extension work](migration.md#current-extension-work)

## D4 — Browser and WebGPU build

**Recommendation:** Ship native desktop first and defer browser distribution. Rune's WebGPU renderer addresses the UI layer. Browser product parity would also require a designed bridge for local history and CLI processes, or an explicitly limited fixture/view-only offering. That adds a distinct data and authority boundary.

**Options:** Desktop only, a limited browser demo/viewer, or a separately scoped browser companion with a verified desktop transport and authorization model. [Rendering and toolkit](13-tech-stack.md#rendering-and-toolkit)

## D5 — Force stop for external Codex

**Recommendation:** Keep external force termination disabled unless the user expressly chooses it and R3B proves exact executable/worker/thread identity, a dedicated descendant scope, race checks and OS cleanup. Prefer a verified graceful route when available.

**Options:** Graceful only for external workers, or separately labeled **Force stop** when a verified dedicated external worker offers no graceful route. Shared, stale, denied and ambiguous processes remain ineligible. [Codex controls](10-codex-controls.md) · [R3B](implementation/r3-implementation.md#r3b)

## D6 — Plugin scope

**Recommendation:** Ship compiled Rust adapters and features first. Consider an opt-in proof for first-party Luau UI plugins after the shell proves a stable projection/action boundary. Borrow the reference app's hot reload and release embedding where the proof supports them.

**Options:** Compiled Rust only, built-in presentation plugins, or a future user-installable plugin program with separately designed trust, resource limits and permissions. Provider execution and auth stay in the trusted runtime. [Extensibility](07-architecture.md#extensibility-and-gemini-cli)

## D7 — Release packaging and updates

**Recommendation:** Start with a signed Windows 11 x64 per-user installer and manual downloads from the project release page. Verify an arm64 macOS DMG and x64 Linux AppImage next. Add signed opt-in automatic updates on Windows/macOS after R4 proves staging, signature verification and recovery. Let Linux users update via downloads or their package manager.

**Options:** Confirm initial platform/architecture support, release hosting and automatic update policy. Decide whether to add Windows/Linux arm64, macOS Intel or additional Linux package formats as supported deliverables. Signing identity, credentials and runner availability remain unverified. [Packaging proposal](13-tech-stack.md#packaging-and-update) · [R4](implementation/r4-implementation.md)
