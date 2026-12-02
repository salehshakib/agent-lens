param([string]$OutDir)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path $target 'debug/examples/r1e-desktop-verify.exe'
if (!(Test-Path -LiteralPath $exe)) {
    throw 'Build r1e-desktop-verify offline with --features dev-fixtures first.'
}
$work = if ($OutDir) { $OutDir } else { Join-Path $target 'r1e-headless' }
New-Item -ItemType Directory -Force -Path $work | Out-Null
$env:RUNE_CREDENTIALS = 'memory'
$env:RUNE_PERF = '0'

$keys = @{}
foreach ($line in (& $exe --print-keys)) {
    if ($line -match '^([a-z_]+)=(r1[ce]-[a-z0-9-]+)$') { $keys[$Matches[1]] = $Matches[2] }
}
if ($LASTEXITCODE -ne 0 -or $keys.Count -ne 9) { throw 'Fixture keys unavailable.' }

function Tap([double]$Time, [string]$Key) {
    @{ t = $Time; type = 'tap'; key = $Key; wait_s = 5 }
}

function Tree(
    [string]$Name, [array]$Events = @(), [string]$Size = '1440x900',
    [string]$Theme = 'dark', [string]$Scene = ''
) {
    $json = Join-Path $work "$Name.json"
    $argsForRune = @('--size', $Size, '--theme', $Theme, '--scale', '1', '--tree', $json)
    if ($Scene) { $argsForRune += @('--scene', $Scene) }
    if ($Events.Count -gt 0) {
        $script = Join-Path $work "$Name-script.json"
        $eventsWithMark = $Events + @{ t = $Events[-1].t + 0.45; type = 'mark'; name = 'end' }
        ConvertTo-Json -InputObject $eventsWithMark -Depth 8 | Set-Content -LiteralPath $script -Encoding Ascii
        $argsForRune += @('--script', $script, '--at', 'mark:end')
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $result = & $exe @argsForRune
    if ($LASTEXITCODE -ne 0) { throw "Rune replay failed for $Name (exit $LASTEXITCODE)." }
    Write-Host "TREE $Name host_elapsed_ms=$($clock.ElapsedMilliseconds)"
    $result | Write-Host
    return Get-Content -Raw -Encoding UTF8 -LiteralPath $json | ConvertFrom-Json
}

function Confirm([bool]$Pass, [string]$Message) {
    if (!$Pass) { throw "FAIL $Message" }
    Write-Host "PASS $Message"
}

function Focused($Tree, [string]$Key) {
    @($Tree.elements | Where-Object { $_.key -eq $Key -and $_.focused -and $_.focusVisible }).Count -eq 1
}

function Has($Tree, [string]$Key) { $Key -in $Tree.elements.key }
function Shows($Tree, [string]$Text) {
    (ConvertTo-Json -InputObject $Tree -Depth 100 -Compress).Contains($Text)
}

$timeline = @((Tap 0.2 'r1e-filter-warnings'), (Tap 0.5 'r1c-views'), (Tap 0.85 'r1c-view-timeline'), (Tap 1.2 'r1e-timeline-signals'))
$signals = Tree 'timeline-signals' $timeline
Confirm ((Shows $signals 'Possible loop') -and (Shows $signals 'Last check failed') -and
    (Shows $signals 'Last edit') -and (Shows $signals 'Last check') -and
    (Shows $signals 'Has warnings: On') -and (Has $signals $keys.loop_toggle)) 'Signals and Has warnings filters show the loop group and checks evidence links'
$expanded = Tree 'timeline-loop-expanded' ($timeline + (Tap 1.6 $keys.loop_toggle))
Confirm (Shows $expanded 'Hide calls') 'Repeated calls expand in the Timeline group'

$chooserEvents = $timeline + (Tap 1.6 $keys.claude) + (Tap 2.0 $keys.codex) +
    (Tap 2.4 'r1f-child-full') + (Tap 2.8 'r1c-views') +
    (Tap 3.2 'r1c-view-timeline') + (Tap 3.6 'r1e-header-open-parent')
$chooser = Tree 'parent-chooser' $chooserEvents
Confirm ((Has $chooser 'r1e-launch-choice-1') -and (Focused $chooser 'r1e-launch-choice-0')) 'Resumed Codex shows both verified launches and focuses the newest choice'
$linked = $chooserEvents + (Tap 4.0 'r1e-launch-choice-0')
$parent = Tree 'linked-parent' $linked
Confirm (Focused $parent $keys.launch_spawn) 'Session breadcrumb focuses the exact linked Bash launch'
$back = Tree 'linked-back' ($linked + (Tap 4.4 'r1c-back'))
Confirm ((Focused $back 'r1e-header-open-parent') -and (Shows $back 'Has warnings: On') -and
    (Shows $back 'Signals: On')) 'Back restores linked session, Timeline, both filters and the original focus'

$agent = @((Tap 0.2 'r1c-views'), (Tap 0.6 'r1c-view-agents'), (Tap 1.0 $keys.agent_sub))
$agents = Tree 'agent-detail' $agent
Confirm ((Has $agents 'r1e-agent-open-parent') -and (Shows $agents 'Work Claude') -and
    (Shows $agents 'Effort unrecorded')) 'Agent map detail has the parent action, stable profile and missing effort'
$agentParent = $agent + (Tap 1.4 'r1e-agent-open-parent')
$subParent = Tree 'claude-subagent-parent' $agentParent
Confirm (Focused $subParent $keys.sub_spawn) 'Agent map Open parent focuses the exact Claude Agent call'
$agentBack = Tree 'claude-subagent-back' ($agentParent + (Tap 1.8 'r1c-back'))
Confirm (Focused $agentBack 'r1e-agent-open-parent') 'Back restores the Agent map detail and parent-action focus'

$fullChild = @((Tap 0.2 $keys.claude), (Tap 0.6 $keys.codex), (Tap 1.0 $keys.codex_child), (Tap 1.4 'r1f-child-full'))
$child = $fullChild + @((Tap 1.8 'r1c-views'), (Tap 2.2 'r1c-view-timeline'))
$childParent = Tree 'codex-child-parent' ($child + (Tap 2.6 'r1e-timeline-open-parent'))
Confirm (Focused $childParent $keys.child_spawn) 'Timeline lane Open parent focuses the recorded Codex child spawn'
$breadcrumbParent = Tree 'breadcrumb-parent' ($fullChild + (Tap 1.8 'r1e-header-open-parent'))
Confirm (Focused $breadcrumbParent $keys.child_spawn) 'Opening a Codex child as a full session from the modal and activating its parent breadcrumb focuses the same exact spawn'

$accounts = Tree 'accounts' @((Tap 0.2 'r1e-project-settings'), (Tap 0.6 'r1e-project-accounts'))
Confirm ((Shows $accounts 'Work Claude') -and (Shows $accounts 'Unknown') -and
    (Shows $accounts 'Signed out') -and (Shows $accounts 'Unassigned') -and
    (Shows $accounts 'Official status in terminal')) 'Accounts projects simulated signed-out, unverified Unknown, Unassigned and the terminal action'
$settings = Tree 'settings' @((Tap 0.2 'r1e-project-settings'), (Tap 0.6 'r1f-popup-settings'))
Confirm ((Shows $settings 'Context alerts: Off') -and (Shows $settings 'Run statistics')) 'Settings exposes signal controls with context alerts off and generation-safe counts'
$usage = Tree 'usage' @((Tap 0.2 'r1e-project-settings'), (Tap 0.6 'r1c-project-usage'))
Confirm ((Shows $usage 'Work Claude') -and (Shows $usage 'Unassigned') -and
    (Shows $usage 'Model unrecorded')) 'Usage projects stable profile labels, Unassigned and missing model provenance'

$light = Tree 'accounts-light' @() '1440x900' 'light' 'r1e-accounts'
$narrow = Tree 'accounts-narrow' @() '420x760' 'dark' 'r1e-accounts'
Confirm ((Has $light 'r1e-accounts') -and (Has $narrow 'r1e-accounts')) 'Accounts renders in light and narrow dark appearances'
