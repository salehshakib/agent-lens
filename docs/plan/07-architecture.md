# 7. Architecture and file watching

[← 6](06-usage-and-limits.md) · [Plan index](README.md) · [8 →](08-ui.md)

Agent Lens runs a native desktop shell with an in-process Rust runtime that watches local history and supervises provider processes. The shell owns window state and renders sanitized projections. The runtime owns observation, reduction, persistence, and validation of actions. Child CLIs have their own OS processes. Closing a tab releases its detail subscription and leaves the runtime in charge of the work it owns.

## Workspace and dependencies

| Tier | Proposed location | Responsibility |
| --- | --- | --- |
| Entrypoints | `apps/desktop` | Thin binary and shell composition. Starts runtime, loads settings, wires feature actions, owns UI thread and fixture mode. |
| Entrypoints | `apps/installer` | Windows per-user installer or packaging entrypoint if the R4 packaging choice needs its own binary. |
| Feature crates | `features/projects`, `features/transcript`, `features/chat`, `features/inspection`, `features/usage`, `features/accounts`, `features/settings` | All projects, shared transcript, composer and slash cards, agents/files/tasks, usage and limits, profiles, and settings. Introduce each as its milestone needs it. |
| Domain | `crates/model`, `crates/runtime` | Normalized events and reducers in model. Runtime handles source reconciliation, projections, session ownership, supervision orchestration, and host action dispatch. |
| Provider adapters | `crates/adapter-claude`, `crates/adapter-codex`, later `crates/adapter-gemini` | Provider records, protocol mapping, version checks, and capability descriptors. The narrow adapter contract lives in model. |
| Infrastructure | `crates/platform`, `crates/storage` | Filesystem and process primitives, approved native integrations, and SQLite-backed local state through a schema boundary. |
| Rendering | `crates/ui` | Toolkit-specific components, design tokens, typography, and common keyboard/focus behavior. |
| Optional extension tier | `plugins/` | First-party presentation plugins after a capability-scoped Luau proof. Rust adapters own provider control and credential-adjacent operations. |

The desktop composition root wires concrete adapters to runtime. Feature crates consume shared UI components, read models, and narrow host actions. Sibling features communicate through the shell and shared contracts. The model and adapters build without the renderer. The platform layer owns OS-specific calls with small interfaces for file reads, process ownership, and user-initiated system actions.

~~~text
provider histories and metadata     official CLI stdin / stdout / stderr
             |                                     |
    discovery + byte tail                  managed channel supervisor
             |                                     |
             +------ provider adapters ------------+
                            |
               ordered normalized events
                            |
          session reducer + runtime action validation
                 /            |            \
         catalog / ledger    projections   controlled effects
                 |            |            |
             local DB     desktop shell   native platform or CLI
~~~

## Scheduling, storage, and shell updates

- One UI thread handles input, layout, and painting. The proposed Tokio runtime owns asynchronous subprocess I/O, timers, bounded command queues and cancellation. Use a bounded blocking pool for filesystem enumeration, large-record parsing and other synchronous calls. The storage worker serializes writes off the UI thread. No synchronous scan, child wait, quota refresh, or database query runs inside a frame.
- Run an ordered reducer per runtime instance. Ingest events and command completions, derive read models, publish sequenced batches, and persist the affected indexes and aggregates. Bound ingestion per UI wake and coalesce incremental text and progress by stable row. Reserve capacity for approval, ownership, end-of-turn and exit events. A consumer that misses a sequence requests a fresh projection window and keeps its scroll anchor if the row still exists.
- Treat the provider logs as historical evidence. Persist only versioned app-owned preferences, project/source metadata, bounded catalog and source cursors, redacted evidence pointers, aggregates, and permitted view state. Commit a generation cursor and its derived index or ledger updates together so crash recovery can replay safely. Rebuild cached indexes from approved source history when schema or generation invalidation requires it. Keep draft bodies, attachments, queued prompts, and pending approval input in memory by default. [Storage and builds](13-tech-stack.md) · [Security and privacy](14-security.md)
- Each tab subscribes to a paged projection and owns its view state. Opening an inline card or agent popup queries deeper evidence by scoped ID. Tabs or overlays can close without terminating a managed turn. Publish pending requests and completion notifications through the shell for hidden work. On full app quit, settle owned channels and child processes according to the verified scope. A restart re-discovers history and marks lost controls or uncertain delivery explicitly. [Chat runtime](17-chat-runtime.md)

## Terminology

- **Runtime** means the trusted in-process service. **Desktop shell** means the native UI, window, and application lifecycle.
- A **project** identifies a local working root. A **session** is a provider conversation with its source/profile identity. A **lane** is the root or a nested agent activity stream. A **turn** is one provider interaction within that scope.
- An **owned channel** is an official CLI connection opened and verified by this app. An **external session** is observed from local history or attributed evidence. **Stop agent**, **Stop session**, and **Interrupt turn** describe different scopes.
- A **saved profile** scopes provider config home and process environment. An **observation-only root** carries discovery authority.

## Discovery and incremental tailing

1. Resolve approved roots independently per provider and saved profile. Start watching before the initial scan and reconcile hints received during enumeration. Validate source paths, provider IDs, and allowed tree patterns before opening. Prioritize recently updated files, matching liveness markers, selected sessions, and active lanes. Use bounded metadata reads for the sidebar and defer old history replay and ledger backfill.
2. Treat native filesystem notifications as hints. Watch relevant directories and known active task directories or opted-in relay paths. Debounce duplicate hints, schedule a scoped rescan when filenames are absent, and re-stat/rebuild invalid watches with backoff. Avoid a watcher per transcript and broad scans of temporary directories.
3. Poll independently. Initial targets are 500–1,000 ms for selected or live files and 2–5 seconds for recent discovery and metadata in an active window. Sweep older folders with a bounded slower cadence and back off when idle. Reconcile after sleep, project change, midnight rollover, a missing root returning, or an old session becoming active. Reopen small replaced metadata as a single generation.
4. Maintain a file-generation identity, committed byte cursor, bounded overlap for rewrite detection, and bounded pending bytes. Read appended chunks positionally, split LF in bytes, strip the CR in CRLF, accept an initial BOM, and decode complete UTF-8 lines. Keep incomplete records across reads. Consider a valid final object with no newline only after verifying a stable ended file.
5. On replacement, shrink or rewrite, invalidate that generation and replay affected evidence rather than appending it to the prior timeline. Use native file identity where meaningful and supplement it with size, timestamps and bounded content evidence. Handle access denial, sharing violations and temporary disappearance as retryable source states. Use read-only handles with sharing appropriate for active writers. Recheck paths after directory or file replacement. [Claude sources](02-claude-code-data.md) · [Codex sources](03-codex-data.md) · [Path boundaries](14-security.md)

## Parsing, merging, and resource budgets

- Decode versioned and legacy records by shape in the adapter. Count malformed or unknown records without retaining raw lines, field names or payload-bearing errors. Downgrade malformed nested arguments to a generic tool row. Start with 64–256 KiB read chunks and an initial 16 MiB record limit. Skip oversized records to the next newline while reporting a bounded diagnostic.
- Pair Claude content and tool results by explicit block/use IDs. Pair Codex function/custom outputs by thread, turn and call ID. If a structured Codex item has no equivalent ID, use kind, content and occurrence order only when the match is unique within a verified turn. Keep ambiguous evidence as separate or collapsed scoped detail.
- Give live stream events provisional identities and ordered source positions. Bind a new channel once the CLI proves its session/thread ID and gate resume on exact matching identity. Merge durable and provisional copies only when scope and identity agree. A completed result and recorded response usage for the same turn require replacement or deduplication according to their reported scopes. See [session model](04-session-model.md) and [chat runtime](17-chat-runtime.md).
- Preserve file order within each lane. Use event timestamps and deterministic tie-breakers across related lanes without changing lane order. Late child and result evidence updates the originating row. A generation rewrite invalidates its ledger contributions once and preserves stable navigation targets where the same evidence can be re-established.
- Initially batch visible updates every 75–150 ms. Start near 100 timeline summaries per page plus overscan. Evict large bodies, materialize historical details lazily, cap previews, and fetch additional text and hunks by page. Schedule backfill and file-index enrichment behind live observation using time and I/O budgets. Keep daily/project/profile summaries, source progress, and tool outcome counts through compaction without storing raw output.
- Measure on the Windows reference machine. Target first warm sidebar rows within one second and visible appends normally within two seconds. Exercise smooth scrolling through a 1.2 MiB session, an 8 MiB record, a roughly 42 MiB transcript, dozens of live lanes and discovery of 1,800-plus child files. Record baseline and actual hardware, then verify backfill and fallback polling stay responsive.

## CLI supervision and native actions

Resolve an approved absolute provider executable and capabilities per version and profile. Construct OS-native argument lists and a per-child environment in the platform layer, use the recorded approved cwd, and pipe stdin, stdout and stderr separately for supervised structured routes. Native Windows executables are preferred. A shell wrapper is a separately verified route and carries its own quoting and ownership checks. Use the official interactive terminal path for flows requiring a TTY.

One supervisor owns each process handle and channel generation. It drains both output streams, serializes writes, validates requests and delivery receipts, tracks exit and releases its writer claim, and propagates cancellation with deadlines. On Windows, validate early containment of spawned descendants with a Job Object or equivalent vetted ownership boundary. On macOS/Linux, validate process-group ownership and termination semantics independently. Track actual process identity rather than a numeric PID alone. A route that cannot prove identity or descendant scope remains unavailable. Graceful provider control and OS fallback are separate capability decisions.

Use scoped app actions for opening approved paths, copying redacted evidence, selecting a file, revealing it in the system file manager, notifications, and terminal handoff. Project execution approval is local app data. Files, launcher markers, other provider records, and plugin requests cannot convey that authority. [Ownership and controls](17-chat-runtime.md) · [Codex Stop rules](10-codex-controls.md)

## Adding a new agent

Register a permanent adapter ID, label, branding token, source defaults, version or protocol probe and capability descriptor. Claude Code and Codex are ordinary registry entries. Keep adapter-specific decoding and launch protocol under the adapter. The runtime shares process primitives, source authority, event reduction, projections and storage.

| Contract surface | Shared expectation |
| --- | --- |
| Discovery and observation | Return catalog rows, stable session and lane identities, authorized source descriptors and coverage. Use runtime cursors and cancellation. |
| Record and stream decoding | Emit normalized metadata, message and reasoning parts, paired tools, file evidence, child lanes, status, usage and limit samples. Keep sensitive or unclassified payloads inside the allowlist boundary. |
| Linking and attribution | Provide exact IDs or bounded candidate evidence. Runtime verifies profile/project, time, provenance, foreign adapter ownership and cycles. |
| Start, follow-up, chat and control | Describe optional exact capabilities per binary, profile and ownership. Return bound channel/worker identity and typed outcomes, including uncertainty. Route attachment, approval, question, interrupt, Stop and slash actions only when eligible. |
| Model and auth | Provide provenance-labeled model/effort choices and verified official status, sign-in and sign-out routes per profile. The runtime owns switching active profiles. |

The common envelope carries adapter and source scope, project/session/lane IDs, optional turn and parent IDs, stable source cursor or event key, observed timestamp and event kind. The reducer derives signals such as Possible loop and Done without checks from normalized evidence. Keep source IDs used for correlation in the runtime where UI actions can use scoped opaque references. Resolve availability on every invocation so a stale view cannot authorize control. Agent map shows **Stop agent** with an eligibility reason when unavailable.

Desktop Settings hold adapter enablement, observation-only roots, approved profile homes, and per-run defaults. Turning off discovery removes the adapter's data and watches from active views while the supervisor retains responsibility for owned workers. Re-enable with a fresh reconciliation. Default to observing Claude Code and Codex when their roots are available.

## Extensibility and Gemini CLI

Use compiled Rust feature crates for process, filesystem, stateful workflow and provider behavior. The optional Luau tier can host built-in presentation and lightweight commands over a versioned capability contract, with fixture-friendly deterministic state. Development hot reload should replace only a plugin's view and reset its subscriptions. Plugin API and distribution approval are recorded in [Open decisions](open-decisions.md). [Framework and build profiles](13-tech-stack.md)

The prior plan recorded Gemini's documented project-scoped path `~/.gemini/tmp/<project_hash>/chats/` and the documented override `$GEMINI_CLI_HOME/.gemini/tmp/…/chats/`. Upstream source pointed to `session-*.jsonl`. Gemini was absent from the checked command path, so R5 must verify the installed Windows path, on-disk schema, project bucket attribution, append/rewrite pattern and auth scope. Do not infer the path from a project hash. Start with normalized read-only session and tool data plus verified tokens. Gate capabilities such as exact-ID resume, structured chat, model and auth on later versioned proof. [Gemini session management](https://geminicli.com/docs/cli/session-management/) · [Gemini home isolation](https://geminicli.com/docs/cli/enterprise/#user-isolation-in-shared-environments) · [Previously cited record types](https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/services/chatRecordingTypes.ts) · [R5 implementation](implementation/r5-implementation.md)
