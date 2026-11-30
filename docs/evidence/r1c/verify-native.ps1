# Run from the worktree root in an interactive Windows session.
param(
    [ValidateSet('Review', 'WarmCatalog')]
    [string]$Mode = 'Review',
    [string]$ClaudeRoot,
    [string]$CodexRoot,
    [string]$Exe = 'target/debug/examples/r1c-verify.exe'
)
$ErrorActionPreference = 'Stop'
$env:RUNE_PERF = '0'
$env:RUNE_CREDENTIALS = 'memory'
& cargo build --offline --locked -p agent-lens --features dev-fixtures --example r1c-verify
if ($LASTEXITCODE -ne 0) { throw 'R1C example build failed.' }

if ($Mode -eq 'WarmCatalog') {
    foreach ($root in @($ClaudeRoot, $CodexRoot)) {
        if (!$root -or ![IO.Path]::IsPathRooted($root) -or !(Test-Path -LiteralPath $root -PathType Container)) {
            throw 'Both catalog paths must be explicit absolute directories.'
        }
    }
    & $Exe --r1c-catalog $ClaudeRoot $CodexRoot
    if ($LASTEXITCODE -ne 0) { throw 'Warm catalog projection failed.' }
    $windowOutput = @(& $Exe --r1c-native-catalog $ClaudeRoot $CodexRoot | ForEach-Object { Write-Host $_; $_ })
    if ($LASTEXITCODE -ne 0 -or 'PASS native warm sidebar within 1000 ms' -notin $windowOutput) {
        throw 'Native warm sidebar missed the one-second target or did not report a timing.'
    }
    return
}

Write-Host 'Start Narrator with Win+Ctrl+Enter before the window opens.'
Write-Host 'Open Preserve exports after retry and select Views, then Files. Choose Changed.'
Write-Host 'Open the current file. Verify that Narrator reads the dialog and current fixture export. Press Escape and verify focus returns to Open.'
Write-Host 'Open Diff. Verify that Narrator reads the Recorded diff dialog, source-line labels and recorded fixture export. Press Escape.'
Write-Host 'Select Agent map, open fixture-reviewer, verify that Narrator announces the disabled Stop agent and its reason. Use Open transcript, then Back.'
Write-Host 'Resize below 768 points. Tab to All projects, press Enter, then Escape. Verify drawer focus and return focus.'
Write-Host 'Repeat the narrow flow with Windows Contrast themes enabled.'
& $Exe --r1c-native
if ($LASTEXITCODE -ne 0) { throw 'Native review window failed.' }
$reviewed = Read-Host 'Type PASS after every native step above succeeds'
if ($reviewed -cne 'PASS') { throw 'Native review was not confirmed.' }
Write-Host 'PASS native Windows file and recorded diff, Narrator navigation, contrast theme, and narrow focus restoration'

