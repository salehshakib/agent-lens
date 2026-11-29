# Run from the repository root after Cargo.lock and its dependency cache are available.
$env:CARGO_NET_OFFLINE = 'true'
$env:RUNE_GPU_LOG = '1'
$evidence = 'docs/evidence/r0a'
$exe = 'target/debug/agent-lens.exe'

function Invoke-Capture($program, [string[]]$arguments, [int]$expectedExit = 0) {
    $display = $arguments | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }
    Write-Output ('> ' + $program + ' ' + ($display -join ' '))
    & $program @arguments 2>&1 | ForEach-Object { $_.ToString() }
    $result = $LASTEXITCODE
    Write-Output "exit $result"
    if ($result -ne $expectedExit) { throw "$program exited $result, expected $expectedExit" }
}

function Read-Tree($name) {
    Get-Content -Encoding utf8 -Raw "$evidence/$name.json" | ConvertFrom-Json
}

function Confirm-Observation([bool]$condition, [string]$description) {
    if (!$condition) { throw $description }
    Write-Output "Verified $description"
}

function Save-Checkpoint($script, $size, $mark, $name, $scene = 'fresh') {
    Invoke-Capture $exe @('--scene', $scene, '--size', $size, '--scale', '1', '--theme', 'dark',
        '--script', "$evidence/$script.json", '--at', "mark:$mark", '--tree', "$evidence/$name.json")
}

Invoke-Capture 'cargo' @('fmt', '--all', '--', '--check')
Invoke-Capture 'cargo' @('clippy', '--offline', '--workspace', '--all-targets', '--', '-D', 'warnings')
Invoke-Capture 'cargo' @('build', '--offline', '--locked')

$previousAdapter = $env:WGPU_ADAPTER_NAME
try {
    $env:WGPU_ADAPTER_NAME = $null
    foreach ($viewport in 'wide', 'narrow') {
        $size = if ($viewport -eq 'wide') { '1120x760' } else { '420x760' }
        foreach ($scene in 'fresh', 'slash-card') {
            $base = "$evidence/$scene-$viewport"
            Invoke-Capture $exe @('--scene', $scene, '--size', $size, '--scale', '1', '--theme', 'dark',
                '--snap', "$base.png", '--tree', "$base.json")
        }
    }

    foreach ($mark in 'drawer', 'agent-map', 'stopped') {
        Save-Checkpoint 'navigation' '420x760' $mark "nav-$mark"
    }
    Save-Checkpoint 'navigation' '420x760' 'returned' 'nav-run-1'
    Save-Checkpoint 'navigation' '420x760' 'returned' 'nav-run-2'
    Save-Checkpoint 'navigation' '420x760' 'returned' 'nav-reduced-motion' 'reduced-motion'

    foreach ($mark in 'latest', 'older', 'before-resize', 'after-resize') {
        Save-Checkpoint 'transcript-interaction' '1120x760' $mark "transcript-$mark"
    }
    foreach ($mark in 'preedit', 'pasted', 'command-focused', 'command-returned', 'inline-card') {
        Save-Checkpoint 'composer-interaction' '420x760' $mark "composer-$mark"
    }

    Invoke-Capture $exe @('--native', '--trace', "$evidence/native-first-frame.jsonl", '--frames', '1')

    $env:WGPU_ADAPTER_NAME = 'Microsoft Basic Render Driver'
    Write-Output "WGPU_ADAPTER_NAME=$env:WGPU_ADAPTER_NAME"
    Invoke-Capture $exe @('--scene', 'fresh', '--size', '420x760', '--scale', '1', '--theme', 'dark',
        '--snap', "$evidence/warp-fresh-narrow.png")

    $env:WGPU_ADAPTER_NAME = 'Agent Lens R0A unavailable adapter'
    Write-Output "WGPU_ADAPTER_NAME=$env:WGPU_ADAPTER_NAME"
    Invoke-Capture $exe @('--scene', 'fresh', '--size', '420x760', '--scale', '1', '--theme', 'dark',
        '--snap', 'target/r0a-no-adapter.png') 2
} finally {
    $env:WGPU_ADAPTER_NAME = $previousAdapter
}

$first = (Get-FileHash "$evidence/nav-run-1.json").Hash
$second = (Get-FileHash "$evidence/nav-run-2.json").Hash
Confirm-Observation ($first -eq $second) "byte-identical replay trees (SHA-256 $first)"

$drawer = Read-Tree 'nav-drawer'
$map = Read-Tree 'nav-agent-map'
$stopped = Read-Tree 'nav-stopped'
$returned = Read-Tree 'nav-run-1'
$reduced = Read-Tree 'nav-reduced-motion'
Confirm-Observation (($drawer.elements | Where-Object focused).key -eq 'close-projects') 'keyboard focus enters the projects drawer'
Confirm-Observation ('tool-output' -in $returned.elements.key) 'keyboard navigation opens the Export reliability session'
Confirm-Observation (($map.elements | Where-Object focused).key -eq 'stop-agent') 'keyboard focus reaches Stop agent'
Confirm-Observation (@($stopped.elements | Where-Object { $_.text -like 'Stopped *' }).Count -eq 1) 'Stop agent changes the synthetic status'
Confirm-Observation (($returned.elements | Where-Object focused).key -eq 'agents-trigger' -and
    'agent-map' -notin $returned.elements.key) 'Escape dismisses Agent map and returns focus to its trigger'
Confirm-Observation ($reduced.reduced_motion -and ($reduced.elements | Where-Object focused).key -eq 'agents-trigger') 'same focus return with reduced motion'

$latest = Read-Tree 'transcript-latest'
$older = Read-Tree 'transcript-older'
$before = Read-Tree 'transcript-before-resize'
$after = Read-Tree 'transcript-after-resize'
$wideTool = $before.elements | Where-Object key -eq 'tool-output'
$narrowTool = $after.elements | Where-Object key -eq 'tool-output'
Confirm-Observation ('export-history-159' -in $latest.elements.key -and 'export-history-137' -in $older.elements.key -and
    'export-history-137' -notin $latest.elements.key) 'scrolling loads a different virtual range'
Confirm-Observation ($wideTool.focused -and $narrowTool.focused -and $wideTool.selected.Contains("`n") -and
    $wideTool.selected -eq $narrowTool.selected -and $after.viewport[0] -eq 420) 'focus and multiline selection survive the width change'

$preedit = Read-Tree 'composer-preedit'
$pasted = Read-Tree 'composer-pasted'
$command = Read-Tree 'composer-command-focused'
$escaped = Read-Tree 'composer-command-returned'
$inline = Read-Tree 'composer-inline-card'
Confirm-Observation ($preedit.preedit.text -eq 'nihon' -and 'turn-0' -notin $preedit.elements.key) 'synthetic IME preedit receives Return before composer submission'
Confirm-Observation (($pasted.elements | Where-Object key -eq 'composer').text -eq "First line`nSecond line") 'injected multiline paste preserves its newline'
Confirm-Observation (($command.elements | Where-Object focused).key -eq 'slash-files') 'Down moves focus to the slash option'
$draft = $escaped.elements | Where-Object key -eq 'composer'
Confirm-Observation ($draft.focused -and $draft.text -eq '/') 'Escape returns focus to the composer and retains the draft'
Confirm-Observation ('slash-card' -in $inline.elements.key -and 'slash-command' -in $inline.elements.key) 'Enter opens the Files card inline'
