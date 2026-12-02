param([string]$Exe)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
if (!$Exe) { $Exe = Join-Path $target 'debug/agent-lens.exe' }
if (!(Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw 'Build the regular executable with dev-fixtures before running this review.'
}

$base = Join-Path ([IO.Path]::GetTempPath()) ('agent-lens-r1f-native-' + [guid]::NewGuid().ToString('N'))
$source = Join-Path $base 'Fixture Claude'
New-Item -ItemType Directory -Path (Join-Path $source 'projects/demo') -Force | Out-Null
$session = '17000000-0000-4000-8000-000000000001'
$record = @{
    type = 'user'
    uuid = '17000000-0000-4000-8000-000000000002'
    sessionId = $session
    timestamp = '2026-11-30T12:00:00.000Z'
    message = @{ role = 'user'; content = 'Review the sample export' }
} | ConvertTo-Json -Compress
Set-Content -LiteralPath (Join-Path $source "projects/demo/$session.jsonl") -Value $record -Encoding Ascii

$prevClaude = $env:CLAUDE_CONFIG_DIR
$prevCodex = $env:CODEX_HOME
$prevCredentials = $env:RUNE_CREDENTIALS
try {
    $env:CLAUDE_CONFIG_DIR = Join-Path $base 'unused-claude-home'
    $env:CODEX_HOME = Join-Path $base 'unused-codex-home'
    $env:RUNE_CREDENTIALS = 'memory'

    Write-Host "Choose another folder, select Browse, then choose this folder in the Windows picker.`n$source"
    Write-Host 'Confirm the chosen path appears, approve the folder, open the sample session, then close Agent Lens.'
    & $Exe --r1c-launch $base
    if ($LASTEXITCODE -ne 0) { throw "Agent Lens exited $LASTEXITCODE." }

    Write-Host 'On relaunch, verify the sample is still available. Open Settings, remove the approved folder, and confirm the source disappears before closing.'
    & $Exe --r1c-launch $base
    if ($LASTEXITCODE -ne 0) { throw "Agent Lens exited $LASTEXITCODE." }

    if ((Read-Host 'Enter PASS after both windows behaved as described') -cne 'PASS') {
        throw 'Native folder approval review did not pass.'
    }
    Write-Output 'PASS native Windows folder chooser, immediate observation, retained approval and removal'
} finally {
    $env:CLAUDE_CONFIG_DIR = $prevClaude
    $env:CODEX_HOME = $prevCodex
    $env:RUNE_CREDENTIALS = $prevCredentials
}
