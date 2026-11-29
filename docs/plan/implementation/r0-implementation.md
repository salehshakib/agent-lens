# R0 implementation — Desktop foundation

[Plan index](../README.md) · [Milestones](../15-milestones.md) · [R1 →](r1-implementation.md)

R0 proves the desktop shell, platform boundary, and development loop. The milestones use the crate responsibilities in [architecture](../07-architecture.md). Each phase has one implementation owner. Start the candidate proof once the user approves it and selects where to put the workspace. Publish the proof with platform, toolkit revision, and observations for the [framework decision](../open-decisions.md).

## R0A

**Native shell and toolkit proof.** Own `apps/desktop` and `crates/ui` for the approved candidate.

- [x] Pin one Rune revision for the candidate workspace and document toolchain, SDK, linker, font, and GPU prerequisites. Use a thin native shell with app-owned labels, palettes, and layout.
- [x] Prototype the All projects sidebar, virtualized selectable transcript, composer, inline slash card, and anchored agent popup with synthetic content. Exercise narrow layout, a long code/tool row, and resize or high-DPI changes without losing the focused row.
- [ ] Verify input routing, text selection, multiline clipboard and paste, IME composition, the accessibility tree, and focus return from an overlay. Check keyboard-only motion through the layout and reduced motion.
- [x] Wire deterministic fixture input and headless `--snap`, `--tree`, and `--script` to the same shell used for the window. Keep wall clock, real files, provider processes, and network out of this mode.
- [x] Record Windows DX12 adapter selection, low-capability or unavailable GPU behavior, first frame, and scroll behavior. Record macOS Metal and Linux Vulkan evidence on available runners or machines and label gaps. Leave browser and plugin exposure pending their [decisions](../open-decisions.md).

[Windows evidence and manual checks](../../evidence/r0a/README.md)

**Verify.** On Windows 11 x64, build the pinned revision from a clean checkout and inspect a normal window with mouse and keyboard, a screen reader, and a real IME. Save fixture PNG and element tree for a fresh chat and an opened card at wide and narrow sizes. Script navigation and Escape focus return twice with the same synthetic seed. Record screenshots or measurements per OS with GPU backend, font set, scale, and viewport. If a critical UI or build path falls short, document the exact limitation and keep the framework choice open.

## R0B

**Runtime and platform process boundary.** Own `crates/runtime` and `crates/platform` after the candidate shell establishes the UI integration shape.

- [x] Start the proposed async runtime outside the UI thread. Prototype command intake, a bounded projection channel, UI wakeups, and a way to request a fresh snapshot after a sequence gap. Represent startup, running, draining, exited, and failed states explicitly.
- [x] Keep spawn policy in platform code. Resolve the installed native executable from an approved local path, set a validated cwd and profile-specific environment, and pass typed arguments. Separate stdin, stdout, and stderr. Frame bounded UTF-8 JSONL, handle CRLF, and keep reader and writer progress independent.
- [x] On Windows, prototype launch and retained process identity, descendant containment with a Job Object, and graceful request before escalation for an explicitly owned child. Prove which operations work with the verified install layout. Specify equivalent process group ownership and signal checks on macOS/Linux with independent gates.
- [x] Define how shutdown drains exited workers and how an app/window shutdown request handles active work. Preserve uncertain send and terminal outcome metadata on failure. A new app process reacquires observation through discovery and takes control only through independently verified ownership.

[Windows evidence and platform gates](../../evidence/r0b/README.md)

**Verify.** Use a local harmless worker that echoes typed argv and emits partial JSONL, floods stderr, and starts its own disposable child. Include a cwd with spaces and non-ASCII text, a slow reader, and an unrelated sibling process. Verify that only the owned worker/child are cleaned up, the unrelated sibling stays live, and the window handles input while the streams back up. Record platform gaps and keep the corresponding controls unavailable.

**Codex work order.**
- Branch and worktree: `r0/phase-b` · `../agent-lens-wt-r0b`
- Depends on: R0A (shell, headless fixture mode)
- Owns: `crates/runtime`, `crates/platform`, the R0B verify worker example, and the minimal wakeup wiring in `apps/desktop` and `crates/ui`; must not edit: `crates/storage`, R0A fixture output
- Prefetch: Tokio (`process`, `macros`), `windows` Job Object features; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git; Job Object or process checks the sandbox blocks (Codex builds the harness and reports `NEEDS_CLAUDE`)
- User gate: none
- Effort: high — process containment, stream framing and shutdown semantics
- Done when: every checklist box is checked with file:line in `docs/evidence/r0b/README.md`, checks pass, and the Verify steps are recorded with platform gaps labelled.

## R0C

**Storage and reproducible build loop.** Own `crates/storage`, app startup wiring, and build configuration after R0A and R0B confirm the shell/runtime integration.

- [x] Identify OS-local data and config locations and the app-level schema. Set up versioned migrations for settings, approved roots, profiles, navigation anchors, derived catalog and ledger metadata. Keep provider transcripts and credentials in provider homes. Keep draft and attachment contents in runtime memory unless a later explicit decision authorizes persistence.
- [x] Give runtime one bounded storage writer. Carry transaction boundaries and source generation identity through the cache contract. Show an explicit recovery state for incompatible schema, busy or inaccessible storage, and recoverable cache damage. Never treat a write failure as an acknowledged send.
- [x] Record the fast local iteration path, profiling configuration, and reproducible release profile. Keep fixture and diagnostic tools out of production builds unless an explicit build feature enables them. Measure incremental compile/link time before adding cached linker or profile complexity.
- [x] Document the sanitized fixture loader and headless capture conventions for downstream phases. Record fixture source revision, platform, dimensions, deterministic time, and stable keys with each baseline. Pin the workspace lockfile and add build, format, lint, and dependency-direction checks.

**Verify.** Run formatting, linting, and locked debug and release builds on available targets. Restart a fixture session through clean startup, an older schema, and a simulated interrupted migration on disposable app data. Confirm that retained preferences and view anchors survive, the derived cache can be rebuilt, the release build omits developer fixture entrypoints, and a fixed fixture produces the same semantic tree on two runs.

**Codex work order.**
- Branch and worktree: `r0/phase-c` · `../agent-lens-wt-r0c`
- Depends on: R0A, R0B
- Owns: `crates/storage`, app startup wiring in `apps/desktop`, workspace build configuration and check scripts; must not edit: `crates/platform` process code, `crates/ui` components
- Prefetch: the SQLite binding and migration crates chosen in [tech stack](../13-tech-stack.md); Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: git; release build timing if the sandbox skews it
- User gate: none
- Effort: high — schema, migrations, recovery states and build profiles
- Done when: every checklist box is checked with file:line in `docs/evidence/r0c/README.md`, checks pass, the Verify steps are recorded, and the R1 handoff list is published.

[Windows evidence and R1 handoff](../../evidence/r0c/README.md)

**Handoff.** Publish the approved toolkit choice, reproducible Windows build, OS compatibility record, platform process capability evidence, storage schema boundary, and fixture commands for R1. See [tech stack and build profiles](../13-tech-stack.md).
