# Run from the worktree root with the locked offline cache populated.
param(
    [ValidateSet('All', 'Required', 'Captures')]
    [string]$Group = 'All',
    [string]$Log = 'docs/evidence/r1u/checks.txt',
    [switch]$AppendLog
)

$ErrorActionPreference = 'Stop'
$env:CARGO_NET_OFFLINE = 'true'
$env:CARGO_TERM_COLOR = 'never'
$env:RUNE_GPU_LOG = '1'
$env:RUNE_PERF = '0'
$env:RUNE_CONTRAST = $null
$env:RUNE_INCREASE_CONTRAST = $null
$env:RUNE_REDUCE_TRANSPARENCY = $null
$env:RUNE_TEXT_SCALE = $null
$env:RUNE_CREDENTIALS = 'memory'

$evidence = 'docs/evidence/r1u'
$exe = 'target/debug/agent-lens.exe'
$script:failed = $false
if (!$AppendLog) {
    Set-Content -LiteralPath $Log -Encoding utf8 -Value 'Agent Lens R1U verification'
}

function Write-CheckLog([string]$Line) {
    Add-Content -LiteralPath $Log -Encoding utf8 -Value $Line
    Write-Host $Line
}

function Confirm-Check([bool]$Condition, [string]$Description) {
    if ($Condition) {
        Write-CheckLog "PASS $Description"
    } else {
        Write-CheckLog "FAIL $Description"
        $script:failed = $true
    }
}

function Invoke-Check([string]$Program, [string[]]$Arguments) {
    $display = $Arguments | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }
    Write-CheckLog ''
    Write-CheckLog ("> $Program " + ($display -join ' '))
    $ErrorActionPreference = 'Continue'
    $output = @(& $Program @Arguments 2>&1 | ForEach-Object { $_.ToString() })
    $result = $LASTEXITCODE
    foreach ($line in $output) { Write-CheckLog $line }
    Write-CheckLog "exit $result"
    if ($result -ne 0) {
        $script:failed = $true
        if ($output -match 'no matching package named|attempting to make an HTTP request, but --offline|cannot checkout.*offline') {
            throw 'Offline prerequisite missing. See the command output above.'
        }
        return $false
    }
    return $true
}

function Convert-HexColor([string]$Hex) {
    @(for ($channel = 1; $channel -le 5; $channel += 2) {
        [Convert]::ToByte($Hex.Substring($channel, 2), 16) / 255.0
    })
}

function Get-Luminance([double[]]$Rgb) {
    $linear = foreach ($channel in $Rgb) {
        if ($channel -le 0.04045) { $channel / 12.92 }
        else { [Math]::Pow(($channel + 0.055) / 1.055, 2.4) }
    }
    0.2126 * $linear[0] + 0.7152 * $linear[1] + 0.0722 * $linear[2]
}

function Get-Contrast([string]$Ink, [string]$Fill) {
    $first = Get-Luminance (Convert-HexColor $Ink)
    $second = Get-Luminance (Convert-HexColor $Fill)
    ([Math]::Max($first, $second) + 0.05) / ([Math]::Min($first, $second) + 0.05)
}

function Get-Palette([string]$Source, [string]$Arm, [int]$Count) {
    $match = [regex]::Match($Source, "$Arm\s*=>\s*\[([^\]]+)\]")
    $colors = @([regex]::Matches($match.Groups[1].Value, '#[0-9A-Fa-f]{6}') | ForEach-Object Value)
    if ($colors.Count -ne $Count) { throw "Could not read $Count colours for $Arm from tokens.rs" }
    $colors
}

function Measure-PaletteContrast {
    $source = Get-Content crates/ui/src/tokens.rs -Raw -Encoding utf8
    $focus = [regex]::Match($source, 'focus:\s*if contrast\s*\{\s*color\("(#[0-9A-Fa-f]{6})"\)')
    if (!$focus.Success) { throw 'Could not read the high contrast focus colour from tokens.rs' }
    foreach ($direction in 'Workbench', 'Thread') {
        foreach ($theme in 'Light', 'Dark', 'HighContrast') {
            $palette = if ($theme -eq 'HighContrast') {
                Get-Palette $source '\(_, Theme::HighContrast\)' 8
            } else {
                Get-Palette $source "\(Direction::$direction, Theme::$theme\)" 8
            }
            $semantic = Get-Palette $source "Theme::$theme" 5
            $focusColor = if ($theme -eq 'HighContrast') { $focus.Groups[1].Value } else { $palette[7] }
            $minText = [double]::PositiveInfinity
            $minFocus = [double]::PositiveInfinity
            foreach ($fill in $palette[0..3]) {
                foreach ($color in ($palette[5..7] + $semantic)) {
                    $minText = [Math]::Min($minText, (Get-Contrast $color $fill))
                }
                $minFocus = [Math]::Min($minFocus, (Get-Contrast $focusColor $fill))
            }
            Confirm-Check ($minText -ge 4.5) ('{0} {1} palette minimum text contrast {2:F2}:1' -f $direction, $theme, $minText)
            Confirm-Check ($minFocus -ge 3.0) ('{0} {1} palette minimum focus contrast {2:F2}:1' -f $direction, $theme, $minFocus)
        }
    }
}

function Measure-TreeContrast($Tree, [string]$Name) {
    # This audit covers opaque primary text over a solid ancestral fill.
    $nodes = @{}
    foreach ($node in $Tree.elements) { $nodes[$node.path] = $node }
    $minimum = [double]::PositiveInfinity
    $checked = 0
    $lowestPath = ''
    foreach ($node in $Tree.elements) {
        if (!$node.text -or $node.color -notmatch '^#[0-9a-f]{6}ff$' -or
            $node.opacity -ne 1 -or $node.layerOpacity -ne 1) { continue }
        $path = $node.path
        while ($path) {
            $fill = $nodes[$path].fill
            if ($fill -match '^#[0-9a-f]{6}ff$') {
                $ratio = Get-Contrast $node.color $fill
                if ($ratio -lt $minimum) {
                    $minimum = $ratio
                    $lowestPath = $node.path
                }
                ++$checked
                break
            }
            if ($fill -notmatch '^#[0-9a-f]{6}00$') { break }
            $end = $path.LastIndexOf('/')
            if ($end -lt 0) { break }
            $path = $path.Substring(0, $end)
        }
    }
    Confirm-Check ($checked -gt 0 -and $minimum -ge 4.5) (
        '{0} solid-colour tree text minimum {1:F2}:1 ({2} runs, {3})' -f $Name, $minimum, $checked, $lowestPath
    )
}

function Read-Tree([string]$Path) {
    Get-Content -LiteralPath $Path -Raw -Encoding utf8 | ConvertFrom-Json
}

function Confirm-Frame([string]$Base, [string]$Name, [int]$Width, [string]$Theme, [string]$Screen) {
    $png = [IO.File]::OpenRead((Join-Path (Get-Location) "$Base.png"))
    try {
        $header = [byte[]]::new(24)
        $read = $png.Read($header, 0, $header.Length)
    } finally {
        $png.Dispose()
    }
    $signature = [BitConverter]::ToString($header, 0, 8)
    $pngWidth = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($header, 16))
    $pngHeight = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($header, 20))
    Confirm-Check ($read -eq 24 -and $signature -eq '89-50-4E-47-0D-0A-1A-0A' -and
        $pngWidth -eq $Width -and $pngHeight -eq 760) "$Name PNG $($Width)x760"
    $tree = Read-Tree "$Base.json"
    Confirm-Check ($tree.viewport[0] -eq $Width -and $tree.viewport[1] -eq 760 -and
        $tree.scale -eq 1 -and $tree.dark_system -eq ($Theme -ne 'light') -and
        $tree.accessibility.role -eq 'window' -and !$tree.warnings -and
        "design-screen-$Screen" -in $tree.elements.key) (
        "$Name tree screen, viewport, scale, host appearance, accessibility and warnings"
    )
    Measure-TreeContrast $tree $Name
}

function Save-Matrix([string]$Staging) {
    $hashes = @{}
    foreach ($direction in 'workbench', 'thread') {
        $prefix = if ($direction -eq 'thread') { 'thread-' } else { '' }
        foreach ($screen in 'gallery', 'chat', 'projects', 'agents', 'usage') {
            foreach ($theme in 'light', 'dark', 'high-contrast') {
                $scene = "$($prefix)design-$screen"
                $hostTheme = $theme
                if ($theme -eq 'high-contrast') {
                    $scene = "$scene-hc"
                    $hostTheme = 'dark'
                }
                foreach ($viewport in 'wide', 'narrow') {
                    $width = if ($viewport -eq 'wide') { 1120 } else { 420 }
                    $name = "$direction-$screen-$theme-$viewport"
                    $base = Join-Path $Staging $name
                    $rendered = Invoke-Check $exe @('--scene', $scene, '--size', "$($width)x760",
                        '--scale', '1', '--theme', $hostTheme, '--fps', '60', '--at', '0.25', '--settle',
                        '--snap', "$base.png", '--tree', "$base.json")
                    if (!$rendered) { throw "Headless capture failed for $name. See the command output above." }
                    Confirm-Frame $base $name $width $theme $screen
                    $hash = (Get-FileHash -LiteralPath "$base.png").Hash
                    Confirm-Check (!$hashes.ContainsKey($hash)) "$name PNG unique in the capture matrix"
                    $hashes[$hash] = $name
                    Copy-Item -LiteralPath "$base.png", "$base.json" -Destination $evidence
                    if ($screen -eq 'gallery') {
                        $marks = if ($viewport -eq 'narrow') { 'middle', 'bottom' } else { 'bottom' }
                        foreach ($mark in $marks) {
                            Save-GalleryDetail $scene $hostTheme $width $base $name $mark
                        }
                    }
                }
            }
        }
    }
    Confirm-Check ($hashes.Count -eq 60) 'all 60 direction, screen, theme and viewport combinations captured'
}

function Save-GalleryDetail(
    [string]$Scene, [string]$HostTheme, [int]$Width, [string]$Base, [string]$Name, [string]$Mark
) {
    $detail = "$Base-$Mark"
    if (!(Invoke-Check $exe @('--scene', $Scene, '--size', "$($Width)x760",
        '--scale', '1', '--theme', $HostTheme, '--fps', '60',
        '--script', "$evidence/gallery-scroll.json", '--at', "mark:$Mark",
        '--snap', "$detail.png", '--tree', "$detail.json"))) {
        throw "Gallery scroll capture failed for $Name-$Mark"
    }
    $tree = Read-Tree "$detail.json"
    $visible = if ($Mark -eq 'middle') {
        $tree.elements | Where-Object key -eq 'design-composer-panel'
    } else {
        $tree.elements | Where-Object text -eq 'Diff unavailable'
    }
    $scroll = $tree.elements | Where-Object key -eq 'design-gallery-scroll'
    Confirm-Check ($visible -and $scroll -and $visible.rect[1] -ge $scroll.rect[1] -and
        ($visible.rect[1] + $visible.rect[3]) -le 760 -and !$tree.warnings) (
        "$Name-$Mark reveals the composer or final notice"
    )
    Copy-Item -LiteralPath "$detail.png" -Destination $evidence
}

function Save-KeyboardCheckpoint(
    [string]$Staging, [string]$Mark, [string]$Key, [bool]$Open, [switch]$Reduced, [switch]$Snap
) {
    $scene = if ($Reduced) { 'design-chat-reduced-motion' } else { 'design-chat' }
    $name = if ($Reduced) { "keyboard-reduced-$Mark" } else { "keyboard-$Mark" }
    $base = Join-Path $Staging $name
    $arguments = @('--scene', $scene, '--size', '420x760', '--scale', '1', '--theme', 'dark',
        '--fps', '60', '--script', "$evidence/keyboard.json", '--at', "mark:$Mark", '--tree', "$base.json")
    if ($Snap) { $arguments += @('--snap', "$base.png") }
    if (!(Invoke-Check $exe $arguments)) { throw "Keyboard replay failed at $name" }
    $tree = Read-Tree "$base.json"
    $focused = @($tree.elements | Where-Object focused)
    Confirm-Check ($focused.Count -eq 1 -and $focused[0].key -eq $Key -and $focused[0].focusVisible) (
        "$name visible keyboard focus on $Key"
    )
    Confirm-Check (('design-views-popover' -in $tree.elements.key) -eq $Open -and
        $tree.reduced_motion -eq $Reduced.IsPresent -and !$tree.warnings) (
        "$name expected popover, reduced-motion state and warnings"
    )
    if ($Open -and $Reduced) {
        $menu = $tree.elements | Where-Object key -eq 'design-views-popover'
        Confirm-Check ($menu.opacity -eq 1 -and $menu.layerOpacity -eq 1) (
            "$name popover fully opaque on the first frames after Enter"
        )
    }
    Copy-Item -LiteralPath "$base.json" -Destination $evidence
    if ($Snap) { Copy-Item -LiteralPath "$base.png" -Destination $evidence }
}

$lockHash = (Get-FileHash Cargo.lock).Hash
Write-CheckLog "R1U group $Group on $([Environment]::OSVersion.VersionString) $env:PROCESSOR_ARCHITECTURE"
Write-CheckLog "Cargo.lock SHA-256 $lockHash"

try {
    if ($Group -ne 'Captures') {
        $null = Invoke-Check 'powershell.exe' @('-NoProfile', '-ExecutionPolicy', 'Bypass',
            '-File', 'scripts/check-rust.ps1')
        $null = Invoke-Check 'cargo' @('test', '--workspace', '--offline')
    }
    if ($Group -ne 'Required') {
        Measure-PaletteContrast
        $built = Invoke-Check 'cargo' @('build', '-p', 'agent-lens', '--offline', '--locked',
            '--features', 'dev-fixtures')
        if (!$built) { throw 'Fixture build failed. See the command output above.' }
        $staging = Join-Path 'target' ('r1u-captures-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $staging | Out-Null
        Save-Matrix $staging
        Save-KeyboardCheckpoint $staging 'start' 'design-projects-trigger' $false
        Save-KeyboardCheckpoint $staging 'views' 'design-views-trigger' $false -Snap
        Save-KeyboardCheckpoint $staging 'open' 'design-views-agents' $true
        Save-KeyboardCheckpoint $staging 'returned' 'design-views-trigger' $false
        Save-KeyboardCheckpoint $staging 'opening' 'design-views-agents' $true -Reduced
        Save-KeyboardCheckpoint $staging 'returned' 'design-views-trigger' $false -Reduced
    }
} catch {
    Write-CheckLog "FAIL $_"
    $script:failed = $true
} finally {
    Confirm-Check ((Get-FileHash Cargo.lock).Hash -eq $lockHash) 'Cargo.lock unchanged'
}
if ($script:failed) { exit 1 }
