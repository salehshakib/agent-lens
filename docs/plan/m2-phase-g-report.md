# Phase G report — attachments and mentions

Branch `m2/phase-g`. Extension version `0.1.7`. Implementation and offline checks are complete. The coordinator verified the four CLI routes below. Integrated VS Code acceptance is pending.

## Checklist

| Item | Status | Where |
| --- | --- | --- |
| 1. Review the Phase G split and its chat, security and runtime requirements | Done | [Phase G](m2-implementation.md#L100), [composer and attachments](09-chat.md#L48), [security and privacy](14-security.md#L5), [runtime and ownership](17-chat-runtime.md#L5) |
| 2. 7.1 Issue conversation-scoped opaque IDs and project removable reference-only or included-content chips | Done | [Shared chip contract](../../src/shared/protocol.ts#L542), [host grants](../../src/host/chat/attachments.ts#L256), [webview chips](../../src/webview/panel/chat-attachments.ts#L277) |
| 3. 7.1 Gather a workspace file reference, explicitly included content, an editor range or a pasted screenshot through user action | Done | [Native file and selection gathering](../../src/extension.ts#L838), [user actions](../../src/webview/panel/chat-attachments.ts#L333), [clipboard paste](../../src/webview/panel/chat-attachments.ts#L353) |
| 4. 7.1 Validate adapter support, trust, canonical scope, exclusions, MIME signatures and size totals. Recheck at delivery | Done for Send | [Eligibility](../../src/extension.ts#L200), [host validation](../../src/host/chat/attachments.ts#L449), [delivery](../../src/host/chat/session.ts#L732). Queue delivery is Phase H. |
| 5. 7.2 Add a workspace-scoped `@` picker with keyboard search | Done | [Host search](../../src/host/chat/attachments.ts#L305), [keyboard handling](../../src/webview/panel/chat-attachments.ts#L149), [Chromium replay](../../test/protocol.test.ts#L167) |
| 6. 7.2 Implement the reference fallback, consent for selected excerpts, and version-gated provider encoding with offline replay | Done | [Version gate](../../src/host/adapters/claude-code/attachments.ts#L25), [encoding](../../src/host/adapters/claude-code/attachments.ts#L55), [provider replay](../../test/chat-attachments.test.ts#L150) |
| 7. 7.2 Keep attachment bytes out of logs, persistent state and Agent Lens transcript storage. Preserve the draft and show a precise error for changed or deleted attachments | Done | [History projection](../../src/host/adapters/claude-code/records.ts#L155), [draft preservation](../../test/chat-attachments.test.ts#L239), [private and cross-conversation isolation](../../test/chat-attachments.test.ts#L261) |
| 8. Complete the contract-first A/B/C handoff, integration, regression tests and version bump | Done | [Request validation](../../test/protocol.test.ts#L134), [scope and format tests](../../test/chat-attachments.test.ts#L35), [version](../../package.json#L7) |
| 9. Phase gate — verify native file mentions and PNG, PDF and plain-text document blocks | Done for the coordinator’s fresh-session probes | [CLI evidence](m2-compatibility.md#L89), [reproduction commands](#coordinator-live-cli-checks) |
| 10. Phase gate — verify file, editor selection, screenshot and mention delivery and out-of-scope rejection in VS Code | Needs live check | [Phase gate](m2-implementation.md#L108), [VS Code checks](#coordinator-live-vs-code-checks) |
| 11. Phase gate — pass offline typecheck, tests and build | Done | [Offline checks](#offline-checks) |

## Ownership additions

- `src/host/chat/types.ts` was assigned by the coordinator for the host-to-adapter attachment contract. [Transport types](../../src/host/chat/types.ts#L54)
- `src/host/adapters/claude-code/records.ts` projects a label for selection blocks and drops marked selection contents from flattened user text and fallback titles. [Reader projection](../../src/host/adapters/claude-code/records.ts#L155)
- The lead owns the requested manifest bump, compatibility note, report and tests in `package.json`, `docs/plan/m2-compatibility.md`, `docs/plan/m2-phase-g-report.md`, `test/chat-attachments.test.ts`, `test/protocol.test.ts`, `test/fixtures/chat-attachment-routes.ts` and `test/fixtures/chat-attachments-webview-replay.ts`.
- Workstream A owned `src/host/chat/attachments.ts`. B owned `src/host/adapters/claude-code/attachments.ts`. C owned `src/webview/panel/chat-attachments.ts`. The lead wired them through the existing composer key precedence and panel routing.

## Implementation decisions and limits

- Each draft holds up to eight attachments, 512 KiB per attachment and 560 KiB total. The adapter caps attached stream envelopes at 960 KiB to leave headroom for replay metadata within the existing 1 MiB reader limit. Search visits at most 4,096 entries, goes up to 12 levels deep, and returns up to 32 offers. [Protocol limits](../../src/shared/protocol.ts#L676) · [Search limits](../../src/host/chat/attachments.ts#L50) · [Frame limit](../../src/host/adapters/claude-code/attachments.ts#L8)
- The attachment workspace is the conversation’s canonical working directory within its current trusted VS Code folder. Paths respect nested workspace boundaries and reject links and excluded locations. Editor ranges are read after scope validation. A change to the range’s document version or source file invalidates the snapshot. All attachment content stays in memory until delivery, and the host retires the sent grants on acknowledgment. [Workspace policy](../../src/extension.ts#L200) · [File and selection checks](../../src/host/chat/attachments.ts#L373) · [Delivery checks](../../src/host/chat/attachments.ts#L449)
- The verified native mention shape covers one portable, workspace-relative text path on a plain prompt. Paths with spaces, ranges, multiple references and references mixed with content use workspace-relative text descriptions. The picker issues opaque IDs for file mentions. Unvalidated raw mention tokens are rejected before the provider write. [Encoder](../../src/host/adapters/claude-code/attachments.ts#L29)
- Fresh Claude connections use the shared minimum, currently `2.1.330`. PNG is the only enabled image MIME type. PDF and strict UTF-8 text files use document blocks. Explicitly included editor excerpts use their own plain `text` block. Resumed connections use reference-only mode while typed attachment resume remains unverified. Codex attachment delivery remains unavailable in Phase G. [Version floor](../../src/host/adapters/claude-code/version.ts#L1) · [Worker capability](../../src/host/adapters/claude-code/chat.ts#L199) · [CLI evidence](m2-compatibility.md#L89)
- The official CLI controls its own transcript. Agent Lens’s recovery journal stores only delivery identity and status, and its local projection excludes attachment payloads. Live native replay and persisted history equivalence remain distinct checks. [Recovery contract](../../src/host/chat/types.ts#L126) · [Projection test](../../test/chat-attachments.test.ts#L179)

## Offline checks

All three commands exited 0. The test run used the already installed Playwright module via `AGENT_LENS_PLAYWRIGHT` and the local `chrome` channel via `AGENT_LENS_PLAYWRIGHT_CHANNEL`. Both Chromium replays and the VSIX inspector test ran.

### `npm run typecheck`

```text
> agent-lens@0.1.7 typecheck
> tsc --noEmit
```

### `npm test`

```text
ok 250 - the files vsce would package today pass the inspector
1..250
# tests 250
# suites 0
# pass 250
# fail 0
# cancelled 0
# skipped 0
# todo 0
# duration_ms 4302.31
```

### `npm run build`

```text
> agent-lens@0.1.7 build
> node scripts/build.mjs

  dist\relay\relay.js  5.3kb

Done in 14ms

  dist\webview\panel.js    146.3kb
  dist\webview\sidebar.js   18.9kb

Done in 26ms

  dist\host\extension.js  605.8kb

Done in 46ms
```

## Coordinator live CLI checks

The coordinator’s four fresh-session probes on 2026-11-26 used official Claude Code `2.1.332` on Windows with PowerShell. Each returned exit code 0 and `result.subtype=success`, replayed the matching UUID, and reproduced the fixture code without a tool call. The replay was a string for `@`, `text,image` for PNG, and `text,document` for PDF and plain text. [Probe evidence and flags](m2-compatibility.md#L89)

To reproduce, use PowerShell 7 in a disposable trusted workspace with an already signed-in disposable profile. Prepare `phase-g-probe.png` and `phase-g-probe.pdf` with different benign, visible fixture codes. Capture only scrubbed observations.

```powershell
$claude = Read-Host 'Absolute path to the official claude.exe'
$env:CLAUDE_CONFIG_DIR = Read-Host 'Absolute path to the disposable signed-in profile'
Set-Location -LiteralPath (Read-Host 'Absolute path to the disposable workspace')
& $claude --version
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)

function Invoke-PhaseGProbe {
    param($Content, [string]$Resume = '')
    $id = [guid]::NewGuid().ToString()
    $frame = @{
        type = 'user'
        uuid = $id
        session_id = $Resume
        parent_tool_use_id = $null
        message = @{ role = 'user'; content = $Content }
    } | ConvertTo-Json -Depth 8 -Compress
    Write-Host "Probe UUID $id"
    $phaseGArgs = @('-p', '--input-format', 'stream-json', '--output-format', 'stream-json',
        '--verbose', '--replay-user-messages', '--setting-sources', 'project',
        '--permission-prompts', 'none', '--model', 'haiku')
    if ($Resume) { $phaseGArgs += @('--resume', $Resume) }
    $frame | & $claude @phaseGArgs
}

$mentionCode = [guid]::NewGuid().ToString('N')
Set-Content -LiteralPath './phase-g-probe.txt' -Value $mentionCode -Encoding utf8
Invoke-PhaseGProbe '@phase-g-probe.txt What code is in the referenced file? Do not call any tools.'

$png = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath './phase-g-probe.png').Path))
$imageContent = @(
    @{ type = 'text'; text = 'Transcribe the code visible in the attached image. Do not call any tools.' }
    @{ type = 'image'; source = @{ type = 'base64'; media_type = 'image/png'; data = $png } }
)
Invoke-PhaseGProbe -Content $imageContent

$pdf = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath './phase-g-probe.pdf').Path))
$pdfContent = @(
    @{ type = 'text'; text = 'Transcribe the code visible in the attached PDF. Do not call any tools.' }
    @{ type = 'document'; source = @{ type = 'base64'; media_type = 'application/pdf'; data = $pdf } }
)
Invoke-PhaseGProbe -Content $pdfContent

$textCode = [guid]::NewGuid().ToString('N')
$textContent = @(
    @{ type = 'text'; text = 'Transcribe the code in the attached text document. Do not call any tools.' }
    @{ type = 'document'; source = @{ type = 'text'; media_type = 'text/plain'; data = $textCode } }
)
Invoke-PhaseGProbe -Content $textContent
```

The probes below concern routes that remain gated. Reuse the function and fixtures above. Enter a closed disposable session ID from the corresponding fresh run when prompted. For history checks, compare the provider-owned records with the replay and verify that Agent Lens displays attachment labels without payloads after reopen.

```powershell
$spacedCode = [guid]::NewGuid().ToString('N')
Set-Content -LiteralPath './phase g probe.txt' -Value $spacedCode -Encoding utf8
Invoke-PhaseGProbe '@"phase g probe.txt" What code is in the referenced file? Do not call any tools.'

Invoke-PhaseGProbe -Content $imageContent -Resume (Read-Host 'Closed disposable PNG probe session ID')
Invoke-PhaseGProbe -Content $pdfContent -Resume (Read-Host 'Closed disposable PDF probe session ID')
Invoke-PhaseGProbe -Content $textContent -Resume (Read-Host 'Closed disposable text probe session ID')
```

Record version, exit status, owning session ID, UUID replay, replay block kinds, tool events, and terminal result. For the quoted mention, require the exact fixture code without a tool call before treating the route as native. Other image types and Codex remain out of scope for the enabled routes. [Minimum version check](../../src/host/adapters/claude-code/version.ts#L1)

## Coordinator live VS Code checks

1. Open two workspace folders and two bound conversations. In each conversation, attach a file and select a mention using typing, arrow keys, Enter and Escape. Verify scope, chip labels and removal, and delivery to the intended conversation. Exercise ordinary composer keyboard behavior after picker dismissal.
2. On a fresh owned Claude conversation, attach a selection, paste a benign PNG, and deliberately include a PDF and a plain-text file. Exercise each route individually. Verify the path and line labels, exact fixture recognition, matching replay, and chip retirement on acknowledgment. Check reference-only mode on a resumed conversation, including a selection range and a file whose path contains spaces.
3. Attempt out-of-scope, excluded and symlinked files, invalid signatures, oversized inputs and forged or cross-conversation IDs. Modify or delete an attached file before Send. Verify precise errors, an intact draft and no provider write.
4. Exercise Restricted Mode and toggle private display while the picker or an attachment request is pending. Inspect webview messages, logs, recovery state and Agent Lens transcript projections for exposed attachment contents.
5. In narrow splits and high-contrast themes, check visible focus, keyboard-only attachment and removal, picker selection announcements, Escape precedence and ordinary slash-menu navigation. Restart the extension host and confirm draft attachments were held in memory.
