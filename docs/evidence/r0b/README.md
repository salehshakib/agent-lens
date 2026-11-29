# Agent Lens R0B evidence

## Plan and checklist

> okay i dont want to build an extension
> i want to build something like this with rust agent lens manager with which i will do everything i wanted to do in the extension
>
> ok rune, same repo, archive extension, start R0
> after R0A, run R0B and R0C back to back with codex

R0B builds the runtime and native process boundary in the existing Rune workspace. The proof uses one disposable local worker, exercises it through the Windows launch path and Rune window, and records which controls each platform can support.

1. **Done.** Carry forward the Rune shell and extension archive decision. The desktop entrypoint starts the runtime for the native shell. Headless fixture mode still uses the R0A shell and starts without a runtime. [Desktop entrypoint](../../../apps/desktop/src/main.rs#L3) · [R0A evidence](../r0a/README.md)
2. **Done.** Start Tokio on a dedicated thread. Use bounded command and projection queues, sequenced updates, Rune wakeups and a snapshot request that bypasses command backpressure. The slow-reader proof overfilled the projection queue and recovered from the resulting sequence gap. The projection distinguishes idle, startup, running, draining, exit and failure. [Runtime startup](../../../crates/runtime/src/client.rs#L185) · [Snapshot recovery](../../../crates/runtime/src/client.rs#L94) · [Lifecycle states](../../../crates/runtime/src/lib.rs#L13) · [Rune polling](../../../crates/ui/src/lib.rs#L95)
3. **Done on Windows.** Resolve the caller-approved native executable and cwd on local fixed disks. Pass typed argv and an explicit profile environment. The fixture confirmed a path with spaces, a Unicode cwd, quoted and empty arguments, preserved metacharacters and isolation from the parent environment. Tokio tasks move stdin, stdout and stderr independently. The framing probe exercised split UTF-8 and CRLF, malformed records, oversized-record recovery and an incomplete frame at EOF. [Path validation](../../../crates/platform/src/launch.rs#L33) · [Typed argv](../../../crates/platform/src/launch.rs#L175) · [Environment](../../../crates/platform/src/launch.rs#L209) · [Stream tasks](../../../crates/runtime/src/streams.rs#L42)
4. **Done on Windows.** Create the worker suspended inside a private kill-on-close Job Object, restrict inherited handles to its three pipe ends and retain the process handle and creation time. Verify a normal exit and an escalation after a graceful request. Independent handles confirmed both owned processes exited and the unrelated sibling survived. macOS and Linux process controls need their own capability checks. [Windows launch](../../../crates/platform/src/windows.rs#L82) · [Process verification](../../../apps/desktop/examples/r0b-verify.rs#L129) · [Platform gates](#platform-gates)
5. **Done for the R0B shutdown and restart contract.** Defer an ordinary window close until the runtime finishes. On worker exit, drain both output streams and retain its actual exit code. On a write failure, keep ambiguous delivery distinct from queued input that never started. A new instance starts without prior process authority and will reacquire observation through approved discovery. [Close and quit handlers](../../../crates/ui/src/lib.rs#L186) · [Shutdown and drain](../../../crates/runtime/src/supervisor.rs#L164) · [Delivery settlement](../../../crates/runtime/src/supervisor.rs#L314) · [Restart contract](#shutdown-and-restart)
6. **Done on Windows.** Build and run the disposable worker, exercise graceful and escalated cleanup and verify native window input during blocked stdin. Save full output for validation commands and both verification modes. [Worker](../../../crates/runtime/examples/r0b-worker.rs#L50) · [Native verification](../../../apps/desktop/examples/r0b-verify.rs#L206) · [Full output](checks.txt)

## Environment

| Setting | Value |
| --- | --- |
| Reference environment | Windows 11 x64 26H2 build 26300.10075 |
| Toolchain | Rust 1.99.1, `x86_64-pc-windows-msvc` |
| Rune | `15041b21d7f9728c9c9284be4871d6c0924f11b9` |
| Native renderer | AMD Radeon(TM) Graphics via DX12 |
| Runtime | Tokio 1.54.1 and Serde JSON 1.0.154 |
| Windows bindings | `windows-sys` 0.61.2 |
| Worker install | App-owned copy under `target/r0b-verify/<pid>/approved install/worker.exe`, with a distinct `workspace café 日本` cwd |

Context7 MCP was unavailable. The implementation used the pinned Rune and Tokio sources in the local cache and the read-only OpenCode Rune reference. The reference uses typed argv, separate readers and a hidden worker. R0B establishes a private Job Object before the worker executes. [Windows implementation](../../../crates/platform/src/windows.rs#L82)

## Windows verification

| Scenario | Observation |
| --- | --- |
| Graceful | Stdin blocked while stderr advanced. The verifier stalled its projection reader, detected a sequence gap and received a new snapshot. The worker acknowledged all eight inputs, reported shutdown, emitted the final record, and exited 0. Both readers reached EOF. The worker and descendant exited and the sibling stayed live. |
| Escalation | The worker acknowledged one input and received the graceful request. The private Job Object ended the worker and descendant with escalation code `0xE0000001`. The unrelated sibling stayed live. |
| Uncertain send | Shutdown arrived while the first write was blocked. The stop request was queued and no receipt arrived before escalation. Input 1 stayed uncertain, inputs 2 through 8 were marked unsent, and the terminal projection retained the stdin failure and actual OS exit code. |
| Startup failure | The platform rejected the non-native executable path and returned a failed launch without issuing a process identity. |
| Native window | The verifier posted `WM_CHAR` to its own Win32 window. Rune drew the character in the focused composer in 9.1 ms while the worker projection showed a pending write, no acknowledgment and 65,536 bytes received on stderr. The verifier then posted `WM_CLOSE` while the worker was active and observed the graceful drain, owned job cleanup and surviving sibling. Both owned process handles were signaled before the post-window runtime join. |

The worker emitted two malformed lines, one oversize line and a valid record after that line. It wrote 2,097,152 bytes to stderr on the graceful and escalation runs. The graceful path preserved the last complete JSONL record and counted the unterminated final line. The process verifier independently compared the reported worker creation time with a retained inspection handle. It waited on retained handles for the exact worker and descendant and inspected a separately spawned sibling before disposing of that fixture. [Verifier](../../../apps/desktop/examples/r0b-verify.rs#L129) · [Full output](checks.txt)

The verified install layout is the local fixture copy of a native executable. Provider launch, attach and stop remain gated on verification of the official binary, its version-specific control protocol and its settings. [Provider launch gates](../../plan/17-chat-runtime.md#native-launch-and-configuration)

## Shutdown and restart

The R0B runtime supervises one owned worker per runtime. The command queue and projection queue hold eight entries each. The writer holds eight queued frames, and the runtime records at most 16 accepted send IDs. Stream events use a bounded 32-entry queue. The UTF-8 JSONL payload limit is 64 KiB per record. Ordinary stream updates coalesce on a 75 ms interval. The UI handles at most eight incremental projections on each poll and uses a separate snapshot request if a sequence was missed. Projections contain bounded diagnostics and fixture metadata. [Queue and wakeup code](../../../crates/runtime/src/client.rs#L12) · [Supervisor](../../../crates/runtime/src/supervisor.rs#L14) · [Framing](../../../crates/runtime/src/streams.rs#L8)

An ordinary window close or deferrable quit stops intake and requests graceful shutdown. The shutdown frame takes priority over queued writes after any in-progress frame. The worker gets two seconds before the supervisor can escalate the retained job. After exit or escalation, the supervisor allows two seconds to settle the process and pipe drains. A natural exit keeps its actual code, and the supervisor cleans up remaining owned descendants. The final projection retains exit, escalation, pipe drain and delivery evidence. The normal desktop uses Rune's orderly exit so the entrypoint can join the runtime after the window loop returns. On a forced process exit or OS session end, Windows closes the private job handle. The app may lose in-memory delivery evidence if the OS ends the process early. [Shutdown request](../../../crates/runtime/src/supervisor.rs#L233) · [Drain and outcome](../../../crates/runtime/src/supervisor.rs#L314) · [Desktop join](../../../apps/desktop/src/main.rs#L15)

The next app process starts with fresh queues and no inherited worker authority. The discovery phase will reopen approved histories for the relevant profile, workspace and exact session ID, then reconcile observable acknowledgments. An unresolved send stays paused for explicit retry after reconciliation. A recorded PID or discovered session supplies observation evidence. Controls require proof of the current channel, profile, session and owned OS scope at the time of the action. R0B holds outcomes in memory and leaves discovery and persistence to their planned phases. [Runtime startup](../../../crates/runtime/src/client.rs#L185) · [Ownership and resume](../../plan/17-chat-runtime.md#ownership-and-resume)

## Platform gates

- **Windows.** The disposable native worker verified exact process identity, direct argv launch, independent stdio, graceful shutdown and owned-tree cleanup. Product controls require the corresponding official CLI protocol and configuration checks. OS logoff, abrupt process exit and installed provider behavior were outside the fixture runs.
- **macOS. Needs manual check.** Verify a new process group established before exec, matching worker creation identity and a verified live group owned by the supervisor. Exercise the graceful stdio request, then verify scoped `SIGTERM` and `SIGKILL` independently. Confirm correct behavior for natural leader exit, a stale or reused group ID, a descendant that leaves the group, and liveness of the unrelated sibling.
- **Linux. Needs manual check.** Verify a new process group established before exec and retained leader identity where supported, using a pidfd for the leader and fresh group membership evidence. Verify the safe lifetime of the group identity across exit and reap before any group signal. Run the graceful, `SIGTERM` and `SIGKILL` paths independently, including escaped descendants, permissions errors and unrelated sibling survival.

macOS and Linux launch return `Unsupported` in R0B. Each platform needs a verified ownership lifetime and demonstrated cleanup scope before its process controls can be enabled. [Platform gate](../../../crates/platform/src/lib.rs#L47)

## Commands and full output

From the repository root on Windows with the locked dependencies cached:

```powershell
$env:CARGO_NET_OFFLINE = 'true'
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo build --offline --locked
cargo test --offline --workspace
cargo build --offline --locked --workspace --examples
$env:AGENT_LENS_R0B_UNAPPROVED = 'parent fixture only'
target/debug/examples/r0b-verify.exe process target/debug/examples/r0b-worker.exe
$env:RUNE_GPU_LOG = '1'
target/debug/examples/r0b-verify.exe native target/debug/examples/r0b-worker.exe
target/debug/agent-lens.exe --scene fresh --size 420x760 --scale 1 --tree target/r0b-headless-tree.json
git diff --check
```

Formatting, Clippy, the locked build, workspace tests, both verification modes, the headless smoke check and the whitespace check passed. The workspace currently has zero registered Rust unit or doc tests. The R0B verifier is a standalone example. [Full output and exit codes](checks.txt)

## NEED_FETCH

None pending. The initial offline resolution stopped at missing Mio index data. The refreshed cache and lockfile resolved Mio 1.2.5, Tokio Macros 2.7.2 and WASI 0.11.1+wasi-snapshot-preview1. All completion checks ran offline. [Mio lock entry](../../../Cargo.lock#L1596)

## NEEDS_CLAUDE

None for the Windows R0B verification. Both process and native window scenarios ran in the Codex sandbox.

## Files added

- Platform boundary and native launch. [Manifest](../../../crates/platform/Cargo.toml#L1) · [API](../../../crates/platform/src/lib.rs#L1) · [Launch validation](../../../crates/platform/src/launch.rs#L1) · [Windows jobs and pipes](../../../crates/platform/src/windows.rs#L1)
- Runtime boundary. [Manifest](../../../crates/runtime/Cargo.toml#L1) · [Projection types](../../../crates/runtime/src/lib.rs#L1) · [Queues and runtime thread](../../../crates/runtime/src/client.rs#L1) · [Stream handling](../../../crates/runtime/src/streams.rs#L1) · [Supervisor](../../../crates/runtime/src/supervisor.rs#L1)
- Disposable worker and verifier. [Worker](../../../crates/runtime/examples/r0b-worker.rs#L1) · [Verifier](../../../apps/desktop/examples/r0b-verify.rs#L1)
- Evidence. [README.md](README.md) · [checks.txt](checks.txt)

Updated the workspace manifest and lockfile, desktop and UI manifests and entry points, and the verified R0B checklist. [Workspace manifest](../../../Cargo.toml#L1) · [Desktop manifest](../../../apps/desktop/Cargo.toml#L1) · [UI manifest](../../../crates/ui/Cargo.toml#L1) · [R0B checklist](../../plan/implementation/r0-implementation.md#r0b)
