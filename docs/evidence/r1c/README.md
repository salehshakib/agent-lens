# R1C evidence

## Phase checklist

1. [x] Open All projects with Live, Today, and Earlier rows, paginated historical loading, nested child lanes, source coverage, profile filtering, and exact session links. Provide a concrete unavailable reason when a row's source cannot be materialized.
2. [x] Add Timeline, Files, Agent map, Usage entry point, observed Background tasks, and a native status summary. Use shared projections for views, stable row/list keys, bounded detail pages, keyboard reachability, and explicit latest-follow/Jump to latest behavior.
3. [ ] Show ordered calls, eligible expanded content and agent detail in native overlays. Provide Open transcript, file and recorded diff opening, and read-only Stop agent until the exact scope has a verified control. Apply private-display projection to every surface, including notices and copied content.
4. [ ] Share theme, focus, high-contrast, and narrow-window behavior through the desktop shell and the R1U component kit.

## Result by item

| Item | Status | Implementation and verification |
| --- | --- | --- |
| 1 | Verified | All projects groups scoped Live, Today and Earlier sessions, pages Earlier in groups of 25, and opens exact lanes. The fixture checks both profile and provider isolation, paging, missing transcript reasons and child navigation. [Sidebar](../../../apps/desktop/src/features/projects/mod.rs#L45) · [Source projection](../../../apps/desktop/src/features/projects/observer.rs#L332) · [Output](checks.txt) |
| 2 | Verified in the launcher and fixtures | Timeline merges ordered source streams and keeps exact verified ancestry. Files, Agent map, Usage and Background tasks share the observation projection. Chat and Timeline track an independent scroll position, bound pages and expose Jump to latest. The fixture checks the view entries and the scroll and paging flows. [Timeline projection](../../../apps/desktop/src/features/transcript/rows.rs#L77) · [Paging and following](../../../apps/desktop/src/features/transcript/mod.rs#L60) · [Inspection views](../../../apps/desktop/src/features/inspection/mod.rs#L22) · [Session shell](../../../apps/desktop/src/features/transcript/shell.rs#L762) · [Output](checks.txt) |
| 3 | Pending native Windows review | The modal opens ordered eligible call evidence, the exact agent transcript, an approved current file and a recorded diff. Stop agent is disabled with a reason. Headless replay verifies dialog content, focus restoration and privacy in the rendered tree. Private display gates worker detail reads and link labels, so selection and copy use displayed text. [Disclosure and focus](../../../apps/desktop/src/features/transcript/shell.rs#L396) · [Agent controls](../../../apps/desktop/src/features/inspection/agents.rs#L260) · [File and diff](../../../apps/desktop/src/features/inspection/details.rs#L242) · [Worker projection](../../../apps/desktop/src/features/projects/observer.rs#L384) · [Output](checks.txt) |
| 4 | Pending native Windows review | The observation shell applies R1U light, dark and high-contrast tokens and focus styles, with a modal drawer below 768 points. Headless scripts verified the wide layout, control fit and narrow keyboard flow in all three appearances. [Appearance and drawer](../../../apps/desktop/src/features/transcript/shell.rs#L610) · [Headless harness](verify-headless.ps1) · [Output](checks.txt) |

The regular executable opens the R1C observation window. It reads saved profile-to-root approvals and the Private display preference through the existing storage worker. Codex archives use the same saved home approval. A saved provider home grants observation authority only. The retained schema lacks a separately typed project approval, so the regular launcher leaves the file-preview project scope empty. The native review harness supplies an independently approved disposable project. The R0 runtime still drains and joins on exit, and the existing design scenes retain their tooling commands. [Launcher](../../../apps/desktop/src/main.rs#L64) · [Launch replay](../../../apps/desktop/src/features/transcript/fixture.rs#L529)

## Implementation choices

- All projects reads the R1A catalog first. The worker materializes selected sessions and a bounded recent working set with R1B. Nested links reflect the relationships materialized so far. Read errors and the 64 MiB per-source paging threshold surface as availability reasons. The worker checks the OS local date and starts with a UTC-day fallback until that lookup returns. [Observer worker](../../../apps/desktop/src/features/projects/observer.rs#L53)
- Transcript pages hold up to 100 rows and virtualize the larger pages. Inspection pages keep individual tool results, payload text, file lines and diff hunks bounded. Usage exposes the entry and its availability pending the R1D ledger. [Transcript viewport](../../../apps/desktop/src/features/transcript/mod.rs#L60) · [Inspection paging](../../../apps/desktop/src/features/inspection/details.rs#L200) · [Usage](../../../apps/desktop/src/features/inspection/mod.rs#L134)

## Kit gaps

- The public R1U API provides tokens and content components. The observation feature composes the app frame, sidebar drawer, native status and evidence layouts from those primitives. The R1U fixture-specific shell, header and provider icons remain crate-private.
- The kit agent chip covers Working, Waiting, Done and Stopped. The feature uses the shared list and badge components to show other observed states. It uses the existing code and diff components for recorded line numbers and hunk content. [Agent states](../../../apps/desktop/src/features/inspection/agents.rs) · [Recorded diff](../../../apps/desktop/src/features/inspection/details.rs#L291)

## Checks

- `cargo build --offline --locked --workspace` passed. [Output](checks.txt#L5)
- The regular executable's disposable launch replay opened the saved approved session and Timeline, excluded the ambient Codex home, and joined observation, runtime and storage on exit. [Output](checks.txt#L15)
- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rust.ps1` passed dependency directions, formatting, offline Clippy with warnings denied, and the locked build. [Output](checks.txt#L23)
- `cargo test --workspace --offline` exited zero. The workspace reported zero unit and doc tests. [Output](checks.txt#L34)
- `cargo run --offline --locked -p agent-lens --features dev-fixtures --example r1c-verify -- --r1c-replay` passed exact lane scope, presence-only unavailability, Private display, and current-file and recorded-diff checks. [Output](checks.txt#L93)
- `powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1c/verify-headless.ps1` passed the Rune tree and script assertions. Generated trees are in the ignored `target/r1c-headless` directory. [Output](checks.txt#L102)
- The prior R1C performance replay materialized 44,359,429 bytes and discovered 1,805 child files in 19,949 ms. Under 36 concurrent child writes, the shared projection showed the append in 680 ms. [Output](checks.txt#L254)

| Headless interaction | Frame CPU p95 and over-budget frames |
| --- | --- |
| Earlier catalog paging | 15.344 ms (1 of 39 frames over 16.67 ms) |
| Scroll the 1,276,849-byte Timeline | 14.899 ms (3 of 135 frames over 16.67 ms) |
| Load older events in the Timeline | 16.230 ms (6 of 177 frames over 16.67 ms) |
| Jump to latest in the Timeline | 16.097 ms (9 of 213 frames over 16.67 ms) |

Rune excludes the first frame when counting over-budget frames. The table records sandbox debug timing. Reference-machine measurements remain open.

## NEED_FETCH

None. The workspace and R1C fixture resolved from the locked offline cache.

## Needs the user

**User decision 2026-11-30:** the Narrator / native manual review below is waived. The user found the result okay and will review the UI directly once the app is complete. Items 3 and 4 are ticked on the fixture and headless evidence; the steps stay here for reference.

1. Run the native viewer and Narrator review in an interactive Windows session. The script builds the example and uses a disposable fixture for the approved file and historical diff.

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1c/verify-native.ps1 -Mode Review
   ```

   After every prompted step succeeds, enter `PASS`. A passing run exits zero and prints the line below.

   ```text
   PASS native Windows file and recorded diff, Narrator navigation, contrast theme, and narrow focus restoration
   ```

2. Profile a representative approved Windows catalog. Place the approved representative copies at `target/r1c-real-catalog/claude` and `target/r1c-real-catalog/codex`. Record OS, hardware, catalog size and the native startup timings.

   ```powershell
   $catalog = Join-Path (Get-Location) 'target/r1c-real-catalog'
   powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1c/verify-native.ps1 -Mode WarmCatalog -ClaudeRoot (Join-Path $catalog 'claude') -CodexRoot (Join-Path $catalog 'codex')
   ```

   Capture the elapsed times and close the window after the result prints. The command passes when it exits zero and prints both lines.

   ```text
   PASS warm catalog: nonempty projection in 1000 ms or less
   PASS native warm sidebar within 1000 ms
   ```

3. Recheck scrolling on the Windows reference machine. Run the headless harness below and compare its `long-scroll`, `long-older` and `long-latest` frame statistics. For 60 fps, a frame has 16.67 ms. The debug sandbox recordings report over-budget frames. In the interactive fixture, verify that paging and scrolling keep the current row visible and that Jump to latest resumes follow.

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1c/verify-headless.ps1
   & target/debug/examples/r1c-verify.exe --r1c-native-long
   ```

   The headless script exits zero and prints `PASS Jump to latest resumes following`. Review the reported scroll-frame timings and record whether the reference machine stays responsive.
