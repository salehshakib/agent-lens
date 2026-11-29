# R3 implementation — Independent Codex control

[← R2](r2-implementation.md) · [Plan index](../README.md) · [R4 →](r4-implementation.md)

R3 extends conversation-scoped launch and observation to standalone Codex work. Reuse the established session catalog, common transcript, background projections and ownership contract. Each phase has one implementation owner. Qualify capabilities using the installed executable, OS, launch style, target, and recorded evidence. The commands and limitations are tracked under [Codex controls](../10-codex-controls.md).

## R3A

**Fresh runs and exact follow-up.** Own the Codex adapter's `exec` transport and its normalized start/resume actions.

- [ ] Resolve and version-check the supported native binary. Record any verified installed shim-to-native route as a separately supervised process path. Pass typed arguments, validated cwd and profile environment, and deliver the UTF-8 prompt through stdin. Keep bounded stdout/stderr streams.
- [ ] Offer a fresh run scoped to approved folder, profile, model/effort and background intent. Use Full access as the visible default for fresh/resume, with Workspace write available per run and an explicit advanced Git-check option only when supported. Preserve a draft if trust, managed policy or mode compatibility blocks launch.
- [ ] Follow up on the exact recorded top-level thread in its original profile and cwd. Serialize owned writers, honor CLI writer contention, and verify startup UUID before granting stream/control attribution. Preserve exit, terminal and incomplete-coverage reasons while tailing the persisted rollout.
- [ ] Feed completed and provisional items into the shared composer, transcript, token ledger and Background tasks using versioned record translations and R2 reconciliation. Keep the original draft and request details for explicit recovery after failure.

**Verify.** Replay legacy/current rollout and supported `exec --json`/exact `exec resume --json` shapes with duplicate and mismatched thread IDs. In a disposable authorized project, verify one fresh and one exact resume, both permission modes and each transition across resume, profile/cwd binding, and friendly active-writer recovery. Use real observed effective permission evidence where possible.

**Codex work order.**
- Branch and worktree: `r3/phase-a` · `../agent-lens-wt-r3a`
- Depends on: R2 merged (composer, reconciliation, ownership contract)
- Owns: the Codex adapter `exec` transport and its normalized start/resume actions; must not edit: `features/*`, the Claude transport
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: one fresh and one exact resume with the live Codex CLI in a disposable authorized project, both permission modes; Codex builds the harness and replay fixtures
- User gate: none
- Effort: high — CLI transport, writer contention and process control
- Done when: every checklist box is checked with file:line in `docs/evidence/r3a/README.md`, checks pass, and the Verify steps are recorded.

## R3B

**Owned and external Stop.** Own platform capability discovery and exact control actions once R3A establishes the owned worker and verified thread identity.

- [ ] For app-owned dedicated workers, retain original process identity and verified descendant scope. Prefer an already-verified graceful route. For external Windows candidates, check provider ownership using correlated rollout and writer-lock evidence, platform process handle/creation identity, user, executable and launch shape. Treat Restart Manager resource association as one piece of evidence.
- [ ] Revalidate scope immediately before dispatch. Distinguish dedicated, shared, ambiguous, stale, permission-denied and unsupported process cases. Expose graceful Stop for a verified external target only when the official or platform path is independently proven. Apply the open decision on separately labeled external Force stop.
- [ ] For a verified owned containment escalation, confirm scope and observe terminal/exit evidence. Handle sibling preservation, target exit races, POSIX group checks where supported, and watcher/watchdog restart behavior. Leave unproven POSIX external routes disabled until there is evidence.
- [ ] Surface Stop agent/Stop session status in the Agent map and eligible run views. Continue observation when a stop fails or times out. Preserve locks, worktree edits and history. Fold in R3C's protocol interrupt separately when it qualifies.

**Verify.** In a disposable Windows session, exercise an owned worker and a verified dedicated external worker alongside an unrelated process. Verify denied or stale candidates, reused process identifiers, shared and ambiguous workers, natural completion races and descendant cleanup. Confirm the sibling stays live and the UI gives the precise unavailable reason. Record external routes as blocked until all identity/scope and control checks pass.

**Codex work order.**
- Branch and worktree: `r3/phase-b` · `../agent-lens-wt-r3b`
- Depends on: R3A merged (owned worker and verified thread identity)
- Owns: platform capability discovery and exact Stop control actions; must not edit: the R3A `exec` transport
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: the disposable Windows session with an owned worker, a dedicated external worker and an unrelated process; Restart Manager and process identity checks on the real machine
- User gate: user decides the open question on separately labeled external Force stop
- Effort: high — process control and Windows identity checks
- Done when: every checklist box is checked with file:line in `docs/evidence/r3b/README.md`, checks pass, and the Verify steps are recorded.

## R3C

**Richer chat through official app-server.** Own versioned transport proof and capability integration using R3A's one-turn baseline.

- [ ] Inspect the installed official app-server stdio command and generated schema. Verify `initialize`, thread start/resume, turn start/interrupt, and streamed items/deltas on exact thread/turn IDs. Keep the official one-turn route available for capabilities and permission modes it covers.
- [ ] Verify approvals and user input, turn steer, attachments, per-thread interrupt in any shared host, and model listing independently. Carry verified capabilities to the common composer. Bind requests to the verified connection, thread, turn and native request ID.
- [ ] Compare profile scope, persisted history, writer conflicts, permission mode parity, durable evidence, and transport error handling to the `exec` route. Publish the minimum evidence required for each exposed capability.

**Verify.** Capture approved, scrubbed versioned app-server examples in disposable profiles and replay two turns with shared-ID mismatches, one successful interrupt, and an approval only if supported. Confirm a separate connection cannot claim an external worker via identity alone. Compare equivalent output and permission behavior against `exec` and document any core parity gap.

**Codex work order.**
- Branch and worktree: `r3/phase-c` · `../agent-lens-wt-r3c`
- Depends on: R3A merged (one-turn baseline)
- Owns: app-server transport proof and capability integration; must not edit: the R3A `exec` route
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: live official app-server probes (`initialize`, thread and turn, interrupt, approvals) and capture of scrubbed examples in disposable profiles
- User gate: none
- Effort: high — new protocol transport, approvals and connection binding
- Done when: every checklist box is checked with file:line in `docs/evidence/r3c/README.md`, checks pass, and the Verify steps are recorded.

## R3D

**Models, official authentication and isolation.** Own independent Codex accounts and model settings using R2J's official-profile controls and R3A/C's versioned capabilities.

- [ ] Use the supported model/effort catalog and current default semantics. Prefer verified `model/list` when app-server provides it, with labeled provenance for eligible alternatives. Show requested values and observed effective settings in Chat and Usage.
- [ ] Wire official sign-in, status and sign-out to the intended `CODEX_HOME`, with profile switching and logout conflict checks reused from R2. Keep credentials and device codes in the official CLI. Apply the [Accounts](../12-accounts.md) allowlist to official status output.
- [ ] Scope model cache, limits and pending work to the verified owning profile/account generation. Invalidate stale samples on change and pause queued delivery when its scope needs revalidation. Preserve unrelated owned sessions until completion or explicit Stop.
- [ ] Run the independent daily Codex workflow with the existing All projects tree, exact Continue, agent drill-down, Background tasks, queue and Files/Usage. Record unsupported actions and the official handoff where applicable.

**Verify.** With two authorized disposable homes, verify independent sign-in, status, sign-out and immediate switching for new work while the existing owner stays scoped. Check observed model/effort, Fresh/Follow up, mixed background visibility and single notification, scoped stop eligibility, and explicit recovery after network or lock errors.

**Codex work order.**
- Branch and worktree: `r3/phase-d` · `../agent-lens-wt-r3d`
- Depends on: R2J, R3A and R3C merged
- Owns: Codex model settings, official auth wiring and profile isolation; must not edit: the R3A and R3C transports
- Prefetch: none expected; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: official Codex sign-in, status and sign-out on two disposable `CODEX_HOME` directories, plus the independent daily Codex workflow check
- User gate: user performs the interactive official sign-in and sign-out and approves the disposable homes
- Effort: high — auth, accounts and profile-scoped state
- Done when: every checklist box is checked with file:line in `docs/evidence/r3d/README.md`, checks pass, and the Verify steps are recorded.
