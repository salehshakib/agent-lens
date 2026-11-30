# Run from the worktree root after building the R1C example.
param([string]$Exe = 'target/debug/examples/r1c-verify.exe')
$ErrorActionPreference = 'Stop'
$env:RUNE_PERF = '0'
$env:RUNE_CREDENTIALS = 'memory'

$out = 'target/r1c-headless'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$keys = @{}
foreach ($line in (& $Exe --r1c-keys)) {
    if ($line -match '^([a-z]+)=(r1c-[a-z0-9-]+)$') {
        $keys[$Matches[1]] = $Matches[2]
    }
}
if ($LASTEXITCODE -ne 0 -or $keys.Count -ne 4) { throw 'Fixture keys unavailable.' }

function Tap([double]$Time, [string]$Key) { @{ t = $Time; type = 'tap'; key = $Key } }
function Key([double]$Time, [string]$Name) { @{ t = $Time; type = 'key'; name = $Name } }
function Scroll([double]$Time, [string]$Key, [double]$Amount) {
    @{ t = $Time; type = 'scroll'; key = $Key; dy = $Amount; dur = 0.2 }
}
function At([double]$Time, $Element) {
    @{
        t = $Time; type = 'tap'
        x = $Element.rect[0] + $Element.rect[2] / 2
        y = $Element.rect[1] + $Element.rect[3] / 2
    }
}
function Tree(
    [string]$Name, [array]$Events = @(), [string]$Size = '1120x760',
    [string]$Theme = 'dark', [string]$Scene = 'r1c'
) {
    $json = Join-Path $out "$Name.json"
    $arguments = @('--scene', $Scene, '--size', $Size, '--theme', $Theme, '--scale', '1', '--tree', $json)
    if ($Events.Count -gt 0) {
        $script = Join-Path $out "$Name-script.json"
        ConvertTo-Json -InputObject $Events -Depth 8 | Set-Content -LiteralPath $script -Encoding ascii
        $arguments += @('--fps', '60', '--script', $script, '--at', [string]($Events[-1].t + 0.45))
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $result = & $Exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "Rune failed rendering $Name." }
    Write-Host "TREE $Name host_elapsed_ms=$($clock.ElapsedMilliseconds) $result"
    return Get-Content -LiteralPath $json -Raw -Encoding utf8 | ConvertFrom-Json
}
function Confirm([bool]$Pass, [string]$Message) {
    if (!$Pass) { throw "FAIL $Message" }
    Write-Host "PASS $Message"
}
function Has($Tree, [string]$Key) { $Key -in $Tree.elements.key }
function Focused($Tree, [string]$Key) {
    @($Tree.elements | Where-Object { $_.key -eq $Key -and $_.focused -and $_.focusVisible }).Count -eq 1
}
function Contains($Tree, [string]$Value) {
    (ConvertTo-Json -InputObject $Tree -Depth 100 -Compress).Contains($Value)
}

$initial = Tree 'catalog'
Confirm ((Has $initial 'Live') -and (Has $initial 'Today') -and (Has $initial 'Earlier') -and
    !(Contains $initial 'Earlier project 43')) 'catalog has Live, Today, Earlier and caps the first Earlier page'
Confirm ((Contains $initial 'Load older') -and (Contains $initial 'Source coverage')) 'catalog has accessible paging action and source coverage'
Confirm (Contains $initial 'This catalog entry has no readable transcript source.') 'presence-only session shows a concrete unavailable reason'

$filtered = Tree 'profile-filter' @((Tap 0.2 'r1c-next-profile'))
Confirm ((Contains $filtered 'r1c-alternate') -and !(Has $filtered $keys.root)) 'profile filter isolates the alternate Codex scope'
$filtered = Tree 'provider-filter' @((Tap 0.2 'r1c-next-provider'))
Confirm ((Has $filtered $keys.root) -and !(Contains $filtered 'Codex alternate profile')) 'provider filter keeps the selected Claude scope'

$paged = Tree 'paged' @((Scroll 0.2 'r1c-project-scroll' -8000))
Confirm (Contains $paged 'Earlier project 43') 'scrolling Earlier loads the next bounded catalog page'

$childFlow = @((Tap 0.2 $keys.child))
$child = Tree 'child' $childFlow
Confirm ((Contains $child 'Review export cases') -and (Has $child $keys.tool) -and
    !(Has $child 'r1c-detail')) 'exact child transcript opens with its own tool call'

$evidenceFlow = $childFlow + @((Tap 0.7 $keys.tool))
$expanded = Tree 'evidence' $evidenceFlow
$detailViewport = @($expanded.elements | Where-Object { $_.key -eq 'r1c-detail-scroll' })[0]
Confirm ($detailViewport.rect[3] -gt 0) 'evidence overlay has a visible scroll viewport'
Confirm ((Contains $expanded 'Fixture read output') -and (Focused $expanded 'r1c-detail-close')) 'eligible tool evidence opens and focuses the modal'
$closedFlow = $evidenceFlow + @((Key 1.3 'Escape'))
$closed = Tree 'restored' $closedFlow
Confirm (!(Has $closed 'r1c-detail') -and (Focused $closed $keys.tool)) 'Escape restores visible focus to the tool trigger'

$private = Tree 'private' ($closedFlow + @((Tap 1.8 'r1c-private'), (Tap 2.3 $keys.tool)))
Confirm ((Contains $private 'Hidden in Private display') -and
    !(Contains $private 'Fixture read output') -and !(Contains $private 'Review export cases') -and
    !(Contains $private 'fixture-reviewer') -and !(Contains $private 'src/export.txt')) 'private display suppresses payloads, paths, and lane identifiers in the accessibility tree'

$viewFlow = @((Tap 0.2 $keys.root), (Tap 0.7 'r1c-views'))
$timeline = Tree 'timeline' ($viewFlow + @((Tap 1.2 'r1c-view-timeline')))
Confirm ((Has $timeline 'r1c-timeline-scroll') -and (Contains $timeline 'Review export cases')) 'Timeline includes verified child evidence'
$agentFlow = $viewFlow + @((Tap 1.2 'r1c-view-agents'), (Tap 1.7 $keys.agent))
$agent = Tree 'agent' $agentFlow
Confirm ((Has $agent 'r1c-agent-open') -and (Contains $agent 'Stop agent') -and (Contains $agent 'verified')) 'Agent detail exposes transcript and a reason for read-only Stop'
$agentChild = Tree 'agent-child' ($agentFlow + @((Tap 2.2 'r1c-agent-open')))
Confirm ((Has $agentChild $keys.tool) -and (Has $agentChild 'r1c-back')) 'Open transcript reaches the exact agent lane and preserves Back'
$background = Tree 'background' ($viewFlow + @((Tap 1.2 'r1c-view-background')))
Confirm ((Has $background 'r1c-background-tasks') -and (Contains $background 'Review export cases')) 'Background tasks displays the observed background call'
$usage = Tree 'usage' ($viewFlow + @((Tap 1.2 'r1c-view-usage')))
Confirm ((Has $usage 'r1c-usage') -and (Contains $usage 'Usage totals unavailable')) 'Usage entry exposes its current availability'

$filesFlow = $viewFlow + @((Tap 1.2 'r1c-view-files'), (Tap 1.7 'r1c-files-Changed'))
$files = Tree 'files' $filesFlow
$open = @($files.elements | Where-Object { $_.key -match '^r1c-file-.*-open$' })[0]
$diff = @($files.elements | Where-Object { $_.key -match '^r1c-file-.*-diff$' })[0]
Confirm ($null -ne $open -and $null -ne $diff) 'Files renders file and recorded diff actions for the applied edit'
$file = Tree 'current-file' ($filesFlow + @((At 2.2 $open)))
Confirm (Contains $file 'Current fixture export') 'native file preview route reads the approved current file in the headless host'
$recorded = Tree 'diff' ($filesFlow + @((At 2.2 $diff)))
Confirm (Contains $recorded 'Recorded fixture export') 'native diff preview route renders the historical patch in the headless host'

foreach ($appearance in @(@('light', 'r1c'), @('dark', 'r1c'), @('dark', 'r1c-hc'))) {
    $theme, $scene = $appearance
    $wide = Tree "wide-$theme-$scene" @() '1120x760' $theme $scene
    $narrow = Tree "drawer-$theme-$scene" @((Key 0.2 'Tab'), (Key 0.7 'Enter')) '420x760' $theme $scene
    $restored = Tree "drawer-restored-$theme-$scene" @((Key 0.2 'Tab'), (Key 0.7 'Enter'), (Key 1.3 'Escape')) '420x760' $theme $scene
    $drawerBounds = @($narrow.elements | Where-Object { $_.key -eq 'r1c-projects-drawer' })[0].rect
    foreach ($controlKey in @('r1c-projects-close', 'r1c-project-search', 'r1c-next-provider', 'r1c-project-tasks')) {
        $controlBounds = @($narrow.elements | Where-Object { $_.key -eq $controlKey })[0].rect
        Confirm ($controlBounds[2] -gt 0 -and $controlBounds[0] -ge $drawerBounds[0] -and
            ($controlBounds[0] + $controlBounds[2]) -le ($drawerBounds[0] + $drawerBounds[2])) "$theme/$scene $controlKey fits inside the drawer"
    }
    Confirm ((Has $wide 'r1c-project-sidebar') -and (Has $narrow 'r1c-projects-drawer') -and
        (Focused $narrow 'r1c-projects-close') -and !(Has $restored 'r1c-projects-drawer') -and
        (Focused $restored 'r1c-projects')) "$theme/$scene wide and narrow drawer keyboard focus"
}

$longFlow = @((Tap 0.2 $keys.root), (Tap 0.7 'r1c-views'), (Tap 1.2 'r1c-view-timeline'),
    (Scroll 1.8 'r1c-timeline-scroll' 2600))
$long = Tree 'long-scroll' $longFlow '1120x760' 'dark' 'r1c-long'
Confirm ((Has $long 'r1c-older-transcript') -and (Has $long 'r1c-jump-latest')) 'scrolling away from the end pauses follow on the 1.2 MiB Timeline'
$olderFlow = $longFlow + @((Tap 2.5 'r1c-older-transcript'))
$older = Tree 'long-older' $olderFlow '1120x760' 'dark' 'r1c-long'
Confirm (Has $older 'r1c-jump-latest') 'older Timeline events remain paged with an explicit return'
$latest = Tree 'long-latest' ($olderFlow + @((Tap 3.1 'r1c-jump-latest'))) '1120x760' 'dark' 'r1c-long'
Confirm (!(Has $latest 'r1c-jump-latest')) 'Jump to latest resumes following'



