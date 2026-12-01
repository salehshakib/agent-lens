# Build the regular executable with dev-fixtures and the R1E desktop example first.
param([string]$OutDir = 'docs/evidence/r1e')

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path $target 'debug/agent-lens.exe'
$fixture = Join-Path $target 'debug/examples/r1e-desktop-verify.exe'
$env:RUNE_CREDENTIALS = 'memory'
$env:RUNE_PERF = '0'
$work = Join-Path $target 'r1e-capture'
New-Item -ItemType Directory -Force -Path $work, $OutDir | Out-Null
$storage = Join-Path $work ('agent-lens-r1e-' + [guid]::NewGuid().ToString('N'))
& $fixture --seed-launch $storage
if ($LASTEXITCODE -ne 0) { throw 'Could not seed isolated launch storage.' }
$keys = @{}
foreach ($line in (& $fixture --print-keys)) {
    if ($line -match '^([a-z_]+)=(r1c-[a-z0-9-]+)$') { $keys[$Matches[1]] = $Matches[2] }
}
if ($LASTEXITCODE -ne 0 -or !$keys.claude -or !$keys.codex -or !$keys.agent_sub) {
    throw 'Fixture keys unavailable.'
}

function Tap([double]$Time, [string]$Key) {
    @{ t = $Time; type = 'tap'; key = $Key; wait_s = 8 }
}

function Capture(
    [string]$Name, [array]$Events, [string]$Expected,
    [string]$Size = '1440x900', [string]$Theme = 'dark'
) {
    $script = Join-Path $work "$Name-script.json"
    $tree = Join-Path $work "$Name-tree.json"
    $snap = Join-Path $OutDir "$Name.png"
    $eventsWithMark = $Events + @{ t = $Events[-1].t + 0.5; type = 'mark'; name = 'capture' }
    ConvertTo-Json -InputObject $eventsWithMark -Depth 8 | Set-Content -LiteralPath $script -Encoding Ascii
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $output = & $exe --r1c-launch $storage --size $Size --theme $Theme --scale 1 --fps 60 `
        --script $script --at mark:capture --tree $tree --snap $snap
    $exit = $LASTEXITCODE
    $output | Write-Output
    Write-Output "exit $exit agent-lens.exe --r1c-launch <disposable> --size $Size --theme $Theme --snap $Name.png"
    if ($exit -ne 0 -or (($output -join "`n") -notmatch 'PASS regular executable joined')) {
        throw "Regular executable did not settle for $Name."
    }
    $rendered = Get-Content -Raw -Encoding UTF8 -LiteralPath $tree
    if ($rendered -notmatch $Expected -or !(Test-Path -LiteralPath $snap)) {
        throw "Missing expected $Name view content ($Expected)."
    }
    Write-Output "PASS $Name from the regular executable ($($clock.ElapsedMilliseconds) ms including startup and capture)"
}

$chat = @((Tap 0.2 $keys.claude))
$timeline = @((Tap 0.2 $keys.claude), (Tap 0.7 'r1c-views'), (Tap 1.1 'r1c-view-timeline'))
Capture 'app-dark' $chat 'Fix export flow'
Capture 'timeline-signals-dark' ($timeline + (Tap 1.5 'r1e-timeline-signals')) 'Last check failed'
Capture 'parent-chooser-dark' ($timeline + (Tap 1.5 $keys.codex) + (Tap 1.9 'r1e-header-open-parent')) 'r1e-launch-choice-1'
$agents = @((Tap 0.2 $keys.claude), (Tap 0.7 'r1c-views'), (Tap 1.1 'r1c-view-agents'))
Capture 'agent-map-dark' $agents $keys.agent_sub
Capture 'agent-detail-dark' ($agents + (Tap 1.5 $keys.agent_sub)) 'r1e-agent-open-parent'
Capture 'accounts-dark' @((Tap 0.2 'r1e-project-accounts')) 'Signed out'
Capture 'settings-dark' @((Tap 0.2 'r1e-project-settings')) 'Context alerts'
Capture 'settings-stats-dark' @((Tap 0.2 'r1e-project-settings'), @{ t = 0.8; type = 'scroll'; key = 'r1c-inspection-scroll'; dy = -620; dur = 0.25 }) 'Run statistics'
Capture 'accounts-light' @((Tap 0.2 'r1e-project-accounts')) 'Signed out' '1440x900' 'light'
Capture 'accounts-narrow-dark' @((Tap 0.2 'r1c-projects'), (Tap 0.6 'r1e-project-accounts')) 'Signed out' '420x760'
$usage = @((Tap 0.2 'r1c-project-usage'), (Tap 1.0 'r1d-filter-day'), (Tap 1.3 'r1d-filter-day'), (Tap 1.6 'r1d-filter-day'))
Capture 'usage-dark' $usage 'r1d-filter-profile'
Capture 'usage-models-dark' ($usage + @{ t = 2.0; type = 'scroll'; key = 'r1c-inspection-scroll'; dy = -700; dur = 0.25 }) 'r1d-model-table'
