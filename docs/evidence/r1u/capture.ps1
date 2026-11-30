# Run from the worktree root with the locked offline cache populated.
param(
    [ValidateSet('All', 'Required', 'Captures')]
    [string]$Group = 'All',
    [string]$Log = 'docs/evidence/r1u/checks.txt',
    [switch]$AppendLog,
    [string]$ReferenceAssets = '../_reference/opencode-rune/docs/assets',
    [string]$ChatReference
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

function Get-ThemeColors([string]$Source, [string]$Binding, [string]$Theme, [int]$Count) {
    $block = [regex]::Match($Source, "(?s)let\s*\[\s*$Binding\s*,[^\]]*\]\s*=\s*match\s+theme\s*\{(.*?)\}\s*\.map\(color\)")
    $arm = [regex]::Match($block.Groups[1].Value, "Theme::$Theme\s*=>\s*(?:\{\s*)?\[([^\]]+)\]")
    $colors = @([regex]::Matches($arm.Groups[1].Value, '#[0-9A-Fa-f]{6}') | ForEach-Object Value)
    if ($colors.Count -ne $Count) {
        throw "Could not read $Count colors from the $Binding palette for $Theme in tokens.rs."
    }
    $colors
}

function Measure-PaletteContrast {
    $source = Get-Content -LiteralPath 'crates/ui/src/tokens.rs' -Raw -Encoding utf8
    $focus = [regex]::Match($source, 'focus:\s*if contrast\s*\{\s*color\("(#[0-9A-Fa-f]{6})"\)')
    if (!$focus.Success) { throw 'Could not read the high contrast focus color from tokens.rs.' }

    foreach ($theme in 'Light', 'Dark', 'HighContrast') {
        $palette = Get-ThemeColors $source 'canvas' $theme 8
        $semantics = Get-ThemeColors $source 'tool' $theme 5
        $code = Get-ThemeColors $source 'added_row' $theme 6
        $focusColor = if ($theme -eq 'HighContrast') { $focus.Groups[1].Value } else { $palette[7] }
        $minText = [double]::PositiveInfinity
        $minFocus = [double]::PositiveInfinity
        foreach ($fill in $palette[0..3]) {
            foreach ($color in ($palette[5..7] + $semantics)) {
                $minText = [Math]::Min($minText, (Get-Contrast $color $fill))
            }
            $minFocus = [Math]::Min($minFocus, (Get-Contrast $focusColor $fill))
        }

        $minCode = [double]::PositiveInfinity
        foreach ($fill in ($palette[1..2] + $code[0..1])) {
            foreach ($color in ($palette[5..6] + $semantics[2, 4] + $code[2..4])) {
                $minCode = [Math]::Min($minCode, (Get-Contrast $color $fill))
            }
        }
        $inverse = Get-Contrast $code[5] $palette[5]
        Confirm-Check ($minText -ge 4.5) ('{0} palette minimum text contrast {1:F2}:1' -f $theme, $minText)
        Confirm-Check ($minCode -ge 4.5) ('{0} code and diff minimum text contrast {1:F2}:1' -f $theme, $minCode)
        Confirm-Check ($inverse -ge 4.5) ('{0} inverse control contrast {1:F2}:1' -f $theme, $inverse)
        Confirm-Check ($minFocus -ge 3.0) ('{0} palette minimum focus contrast {1:F2}:1' -f $theme, $minFocus)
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

function Confirm-Frame([string]$Base, [string]$Name, [int]$Width, [int]$Height, [string]$Theme, [string]$Screen) {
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
        $pngWidth -eq $Width -and $pngHeight -eq $Height) "$Name PNG ${Width}x$Height"
    $tree = Read-Tree "$Base.json"
    Confirm-Check ($tree.viewport[0] -eq $Width -and $tree.viewport[1] -eq $Height -and
        $tree.scale -eq 1 -and $tree.dark_system -eq ($Theme -ne 'light') -and
        $tree.accessibility.role -eq 'window' -and !$tree.warnings -and
        "design-screen-$Screen" -in $tree.elements.key) (
        "$Name tree screen, viewport, scale, host appearance, accessibility and warnings"
    )
    Measure-TreeContrast $tree $Name
}

function Save-Matrix([string]$Staging) {
    $hashes = @{}
    $viewports = @(
        @{ Name = 'wide'; Width = 1440; Height = 900 }
        @{ Name = 'narrow'; Width = 420; Height = 760 }
    )
    foreach ($screen in 'gallery', 'chat', 'changes', 'agents', 'usage', 'projects') {
        foreach ($theme in 'light', 'dark', 'high-contrast') {
            $scene = "rune-$screen"
            $hostTheme = $theme
            if ($theme -eq 'high-contrast') {
                $scene = "$scene-hc"
                $hostTheme = 'dark'
            }
            foreach ($viewport in $viewports) {
                $name = "rune-$screen-$theme-$($viewport.Name)"
                $base = Join-Path $Staging $name
                $size = "$($viewport.Width)x$($viewport.Height)"
                $rendered = Invoke-Check $exe @('--scene', $scene, '--size', $size,
                    '--scale', '1', '--theme', $hostTheme, '--fps', '60', '--at', '0.25', '--settle',
                    '--snap', "$base.png", '--tree', "$base.json")
                if (!$rendered) { throw "Headless capture failed for $name. See the command output above." }
                Confirm-Frame $base $name $viewport.Width $viewport.Height $theme $screen
                $hash = (Get-FileHash -LiteralPath "$base.png").Hash
                Confirm-Check (!$hashes.ContainsKey($hash)) "$name PNG unique in the capture matrix"
                $hashes[$hash] = $name
                Copy-Item -LiteralPath "$base.png", "$base.json" -Destination $evidence
                if ($screen -eq 'gallery') {
                    $marks = if ($viewport.Name -eq 'narrow') { 'middle', 'bottom' } else { 'bottom' }
                    foreach ($mark in $marks) {
                        Save-GalleryDetail $scene $hostTheme $size $base $name $mark
                    }
                }
            }
        }
    }
    Confirm-Check ($hashes.Count -eq 36) 'all 36 screen, theme and viewport combinations captured'
}

function Save-GalleryDetail(
    [string]$Scene, [string]$HostTheme, [string]$Size, [string]$Base, [string]$Name, [string]$Mark
) {
    $detail = "$Base-$Mark"
    if (!(Invoke-Check $exe @('--scene', $Scene, '--size', $Size,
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
        ($visible.rect[1] + $visible.rect[3]) -le ($scroll.rect[1] + $scroll.rect[3]) -and !$tree.warnings) (
        "$Name-$Mark reveals the composer or final notice"
    )
    Copy-Item -LiteralPath "$detail.png" -Destination $evidence
}

function Save-KeyboardCheckpoint(
    [string]$Staging, [string]$Mark, [string]$Key, [bool]$Open, [switch]$Reduced, [switch]$Snap
) {
    $scene = if ($Reduced) { 'rune-chat-reduced-motion' } else { 'rune-chat' }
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

function Save-SidebarCheckpoints([string]$Staging) {
    $checkpoints = @(
        @{ Mark = 'open'; Shown = $true; Name = 'preview-chat-dark-wide'; Snap = $true }
        @{ Mark = 'collapsed'; Shown = $false; Name = 'preview-chat-dark-wide-collapsed'; Snap = $true }
        @{ Mark = 'restored'; Shown = $true; Name = 'keyboard-sidebar-restored'; Snap = $false }
    )
    foreach ($checkpoint in $checkpoints) {
        $base = Join-Path $Staging $checkpoint.Name
        $mark = $checkpoint.Mark
        $arguments = @('--scene', 'rune-chat', '--size', '1440x900', '--scale', '1', '--theme', 'dark',
            '--fps', '60', '--script', "$evidence/keyboard-sidebar.json", '--at', "mark:$mark", '--tree', "$base.json")
        if ($checkpoint.Snap) { $arguments += @('--snap', "$base.png") }
        if (!(Invoke-Check $exe $arguments)) { throw "Sidebar keyboard replay failed at $mark." }
        $tree = Read-Tree "$base.json"
        $sidebar = @($tree.elements | Where-Object key -eq 'design-sidebar')
        $shown = $sidebar.Count -eq 1 -and $sidebar[0].rect[2] -gt 0 -and $sidebar[0].rect[3] -gt 0
        $focused = @($tree.elements | Where-Object focused)
        Confirm-Check ($shown -eq $checkpoint.Shown -and $sidebar.Count -le 1 -and !$tree.warnings) (
            "wide dark sidebar keyboard replay $mark reaches the expected sidebar state"
        )
        Confirm-Check ($focused.Count -eq 1 -and $focused[0].key -eq 'design-projects-trigger') (
            "wide dark sidebar keyboard replay $mark keeps focus on the toggle"
        )
        if ($checkpoint.Snap) {
            Confirm-Frame $base $checkpoint.Name 1440 900 'dark' 'chat'
            Copy-Item -LiteralPath "$base.png" -Destination $evidence
        }
    }
}

function Save-Comparison(
    [string]$ReferencePath, [string]$CaptureName, [string]$OutputName, [switch]$TrimChatAttachment
) {
    $referencePath = (Resolve-Path -LiteralPath $ReferencePath).Path
    $capturePath = (Resolve-Path -LiteralPath (Join-Path $evidence $CaptureName)).Path
    $outputPath = Join-Path (Resolve-Path -LiteralPath $evidence).Path $OutputName
    $reference = $capture = $sheet = $graphics = $font = $null
    try {
        $reference = [System.Drawing.Image]::FromFile($referencePath)
        $capture = [System.Drawing.Image]::FromFile($capturePath)
        $sourceRect = [System.Drawing.Rectangle]::new(0, 0, $reference.Width, $reference.Height)
        if ($TrimChatAttachment -and $reference.Width -eq 957 -and $reference.Height -eq 563) {
            # The provided attachment includes a dark surround outside the app window.
            $sourceRect = [System.Drawing.Rectangle]::new(36, 18, 838, 537)
        }
        $height = $capture.Height
        $referenceWidth = [int][Math]::Round($sourceRect.Width * $height / $sourceRect.Height)
        $gutter = 12
        $header = 44
        $captureX = $referenceWidth + 2 * $gutter
        $width = $captureX + $capture.Width + $gutter

        $sheet = [System.Drawing.Bitmap]::new($width, ($header + $height + $gutter))
        $graphics = [System.Drawing.Graphics]::FromImage($sheet)
        $font = [System.Drawing.Font]::new('Segoe UI', 16, [System.Drawing.GraphicsUnit]::Pixel)
        $graphics.Clear([System.Drawing.Color]::FromArgb(26, 26, 26))
        $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $graphics.DrawString('OpenCode Rune reference', $font, [System.Drawing.Brushes]::White, $gutter, 12)
        $graphics.DrawString('Agent Lens', $font, [System.Drawing.Brushes]::White, $captureX, 12)
        $destination = [System.Drawing.Rectangle]::new($gutter, $header, $referenceWidth, $height)
        $graphics.DrawImage($reference, $destination, $sourceRect, [System.Drawing.GraphicsUnit]::Pixel)
        $graphics.DrawImageUnscaled($capture, $captureX, $header)
        $sheet.Save($outputPath, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        foreach ($resource in $font, $graphics, $sheet, $capture, $reference) {
            if ($null -ne $resource) { $resource.Dispose() }
        }
    }
    $referenceName = Split-Path -Path $referencePath -Leaf
    Confirm-Check (Test-Path -LiteralPath $outputPath -PathType Leaf) "$OutputName compares $referenceName and $CaptureName"
}

function Save-Comparisons {
    Add-Type -AssemblyName System.Drawing
    $chat = $ChatReference
    if (!$chat) { $chat = Join-Path $ReferenceAssets 'showcase-terminal.png' }
    Save-Comparison $chat 'rune-chat-dark-wide.png' 'compare-chat-dark.png' -TrimChatAttachment:([bool]$ChatReference)
    Save-Comparison (Join-Path $ReferenceAssets 'app-hero-dark.png') 'rune-changes-dark-wide.png' 'compare-changes-dark.png'
    Save-Comparison (Join-Path $ReferenceAssets 'app-hero-light.png') 'rune-changes-light-wide.png' 'compare-changes-light.png'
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
        Save-SidebarCheckpoints $staging
        Save-Matrix $staging
        Save-KeyboardCheckpoint $staging 'start' 'design-projects-trigger' $false
        Save-KeyboardCheckpoint $staging 'views' 'design-views-trigger' $false -Snap
        Save-KeyboardCheckpoint $staging 'open' 'design-views-agents' $true
        Save-KeyboardCheckpoint $staging 'returned' 'design-views-trigger' $false
        Save-KeyboardCheckpoint $staging 'opening' 'design-views-agents' $true -Reduced
        Save-KeyboardCheckpoint $staging 'returned' 'design-views-trigger' $false -Reduced
        Save-Comparisons
    }
} catch {
    Write-CheckLog "FAIL $_"
    $script:failed = $true
} finally {
    Confirm-Check ((Get-FileHash Cargo.lock).Hash -eq $lockHash) 'Cargo.lock unchanged'
}
if ($script:failed) { exit 1 }
