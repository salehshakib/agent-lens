# Run from the worktree root after building the R1D desktop example.
param([string]$Exe = 'target/debug/examples/r1d-desktop-verify.exe')
$ErrorActionPreference = 'Stop'
$env:RUNE_PERF = '0'
$env:RUNE_CREDENTIALS = 'memory'

$out = 'target/r1d-headless'
New-Item -ItemType Directory -Force -Path $out | Out-Null

function Tap([double]$Time, [string]$Key) { @{ t = $Time; type = 'tap'; key = $Key } }
function Scroll([double]$Time, [string]$Key, [double]$Amount) {
    @{ t = $Time; type = 'scroll'; key = $Key; dy = $Amount; dur = 0.2 }
}
function Tree(
    [string]$Name, [array]$Events = @(), [string]$Size = '1120x760',
    [string]$Theme = 'dark', [string]$Scene = 'r1d-usage'
) {
    $json = Join-Path $out "$Name.json"
    $arguments = @('--scene', $Scene, '--size', $Size, '--theme', $Theme, '--scale', '1', '--tree', $json)
    if ($Events.Count -gt 0) {
        $script = Join-Path $out "$Name-script.json"
        ConvertTo-Json -InputObject $Events -Depth 8 | Set-Content -LiteralPath $script -Encoding ascii
        $arguments += @('--fps', '60', '--script', $script, '--at', [string]($Events[-1].t + 0.45))
    }
    $result = & $Exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "Rune failed rendering $Name." }
    Write-Host "TREE $Name $result"
    return Get-Content -LiteralPath $json -Raw -Encoding utf8 | ConvertFrom-Json
}
function Confirm([bool]$Pass, [string]$Message) {
    if (!$Pass) { throw "FAIL $Message" }
    Write-Host "PASS $Message"
}
function Has($Tree, [string]$Key) { $Key -in $Tree.elements.key }
function Contains($Tree, [string]$Value) {
    (ConvertTo-Json -InputObject $Tree -Depth 100 -Compress).Contains($Value)
}

$initial = Tree 'usage-initial'
Confirm ((Has $initial 'r1d-usage') -and (Has $initial 'r1d-daily-chart') -and (Has $initial 'r1d-model-table')) 'Usage surface renders summary, daily chart, and model/effort table'
Confirm ((Contains $initial '480,000 tokens') -and (Contains $initial '205,000 tokens')) 'Claude and Codex scoped token totals render'
Confirm ((Contains $initial '84% used') -and (Contains $initial '39% used') -and (Contains $initial '46% used')) 'Independent 5h and 7d quota gauges render'
Confirm ((Contains $initial 'High') -and (Contains $initial 'Critical')) 'Context fill High and Critical warning levels carry text labels'
Confirm ((Contains $initial 'Quota alerts') -and (Contains $initial 'Open usage')) 'Opt-in quota notification links to its exact Usage scope'
Confirm (!(Contains $initial '$') -and !(Contains $initial 'USD') -and !(Contains $initial 'cost')) 'No cost or currency fields appear in Usage'

$table = Tree 'usage-table' @((Scroll 0.2 'r1c-inspection-scroll' -400), (Tap 0.6 'r1d-usage-table-toggle'))
Confirm ((Has $table 'r1d-daily-table') -and (Contains $table 'Hide table')) 'Accessible daily token data table toggles open'

$scoped = Tree 'usage-alert-scope' @((Tap 0.2 'r1d-alert-open-work-5h-80'))
Confirm ((Contains $scoped 'Claude') -and !(Has $scoped 'r1d-provider-Codex')) 'Open usage notification focuses the exact Claude profile scope'

$private = Tree 'usage-private' @() '1120x760' 'dark' 'r1d-usage-private'
Confirm ((Contains $private 'Private model') -and !(Contains $private 'claude-opus-4-6')) 'Private display masks model and project labels'

foreach ($appearance in @(@('light', 'r1d-usage'), @('dark', 'r1d-usage'), @('dark', 'r1d-usage-hc'))) {
    $theme, $scene = $appearance
    $wide = Tree "wide-$theme-$scene" @() '1120x760' $theme $scene
    $narrow = Tree "narrow-$theme-$scene" @() '420x760' $theme $scene
    Confirm ((Has $wide 'r1d-usage') -and (Has $narrow 'r1d-usage')) "Appearance $theme/$scene renders wide and narrow layouts"
}
