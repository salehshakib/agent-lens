# Run from the worktree root with the locked offline cache populated.
param(
    [ValidateSet('All', 'Required', 'Captures', 'Pickers', 'Matrix')]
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

function Measure-PickerDescriptions($Tree, [string]$Name, [string]$Theme) {
    $source = Get-Content -LiteralPath 'crates/ui/src/tokens.rs' -Raw -Encoding utf8
    $themeArm = switch ($Theme) {
        'light' { 'Light' }
        'dark' { 'Dark' }
        'high-contrast' { 'HighContrast' }
    }
    $accent = (Get-ThemeColors $source 'canvas' $themeArm 8)[7] + 'ff'
    $nodes = @{}
    foreach ($node in $Tree.elements) { $nodes[$node.path] = $node }

    $normal = @()
    $selected = @()
    $descriptions = @($Tree.elements | Where-Object key -eq 'picker-description')
    foreach ($node in $descriptions) {
        if (!$node.text -or $node.color -notmatch '^#[0-9a-f]{6}ff$' -or
            $node.opacity -ne 1 -or $node.layerOpacity -ne 1) { continue }
        $path = $node.path
        while ($path) {
            $fill = $nodes[$path].fill
            if ($fill -match '^#[0-9a-f]{6}ff$') {
                $ratio = Get-Contrast $node.color $fill
                if ($fill -eq $accent) { $selected += $ratio }
                else { $normal += $ratio }
                break
            }
            if ($fill -notmatch '^#[0-9a-f]{6}00$') { break }
            $end = $path.LastIndexOf('/')
            if ($end -lt 0) { break }
            $path = $path.Substring(0, $end)
        }
    }

    Confirm-Check ($descriptions.Count -gt 0 -and
        $normal.Count + $selected.Count -eq $descriptions.Count) "$Name every description has an opaque foreground and background"
    foreach ($result in @(
        @{ Name = 'normal row'; Values = $normal }
        @{ Name = 'selected accent row'; Values = $selected }
    )) {
        if ($result.Values.Count -eq 0) {
            Confirm-Check $false "$Name $($result.Name) has a measured description"
            continue
        }
        $minimum = ($result.Values | Measure-Object -Minimum).Minimum
        Confirm-Check ($minimum -ge 4.5) (
            '{0} {1} description minimum {2:F2}:1 ({3} runs)' -f $Name, $result.Name, $minimum, $result.Values.Count
        )
    }
}

function Read-PickerCheckpoint(
    [string]$Staging, [string]$Name, [string]$Scene, [string]$Theme,
    [string]$Replay, [string]$Mark, [switch]$Snap
) {
    $base = Join-Path $Staging $Name
    $hostTheme = $Theme
    if ($Theme -eq 'high-contrast') {
        $hostTheme = 'dark'
        $Scene = "$Scene-hc"
    }
    $arguments = @('--scene', $Scene, '--size', '1440x900', '--scale', '1', '--theme', $hostTheme,
        '--fps', '60', '--script', "$evidence/$Replay.json", '--at', "mark:$Mark", '--tree', "$base.json")
    if ($Snap) { $arguments += @('--snap', "$base.png") }
    if (!(Invoke-Check $exe $arguments)) { throw "Picker replay failed at $Name." }
    if ($Snap) {
        Confirm-Frame $base $Name 1440 900 $Theme 'chat'
        Copy-Item -LiteralPath "$base.png" -Destination $evidence
    }
    Read-Tree "$base.json"
}

function Confirm-PickerContents($Tree, [string]$Name, [string]$Mark, [bool]$Codex) {
    $elements = $Tree.elements
    $keys = $elements.key
    $menu = $elements | Where-Object key -eq 'design-composer-choices'
    $trigger = if ($Mark -eq 'modes') { 'design-mode-picker' } else { 'design-model-picker' }
    $trigger = $elements | Where-Object key -eq $trigger
    $focused = @($elements | Where-Object { $_.focused -and $_.focusVisible })

    Confirm-Check ($menu -and $menu.opacity -eq 1 -and $menu.layerOpacity -eq 1 -and $trigger.expanded -and
        $focused.Count -eq 1 -and $focused[0].path.StartsWith($menu.path + '/')) "$Name expanded picker with visible row focus"
    Confirm-Check (('design-ultracode' -in $keys) -eq !$Codex) "$Name Ultracode matches the current agent"
    $effort = 'design-effort-low', 'design-effort-medium', 'design-effort-high', 'design-effort-xhigh', 'design-effort-max'
    Confirm-Check (@($effort | Where-Object { $_ -notin $keys }).Count -eq 0) "$Name all five effort choices"

    if (!$Codex) {
        Confirm-Check ('design-effort-picker' -notin $keys) "$Name Claude composer has one effort control"
    }
    $title = if ($Mark -eq 'models') { 'Select a model' }
        elseif ($Codex) { 'Codex permissions' }
        else { 'Modes' }
    Confirm-Check ($title -in $elements.text) "$Name has the $title header"
    if ($Mark -eq 'modes') {
        Confirm-Check ('Shift plus Tab to switch modes' -in $elements.label) "$Name has the Shift+Tab hint"
        $modeKeys = if ($Codex) {
            'design-mode-workspace', 'design-mode-full-access'
        } else {
            'design-mode-default', 'design-mode-accept-edits', 'design-mode-plan', 'design-mode-auto'
        }
        Confirm-Check ('design-mode-bypass-permissions' -notin $keys -and
            @($modeKeys | Where-Object { $_ -notin $keys }).Count -eq 0) "$Name allowed permission modes"
    } else {
        $modelKeys = 'design-model-claude-default', 'design-model-opus', 'design-model-sonnet', 'design-model-fable',
            'design-model-haiku', 'design-model-codex-default', 'design-model-codex'
        $chip = $elements | Where-Object key -eq 'design-model-picker'
        $model = if ($Codex) { 'gpt-6.2-sol' } else { 'Opus 5.5' }
        Confirm-Check ('design-model-list' -in $keys -and
            @($modelKeys | Where-Object { $_ -notin $keys }).Count -eq 0) "$Name all seven models in the scroller"
        Confirm-Check ($chip.label -like "*$model*High*") "$Name composer chip shows model and effort"
        if (!$Codex) {
            $hint = $elements | Where-Object { $_.key -eq 'picker-agent-hint' -and $_.text -eq 'Starts a new Codex chat' }
            Confirm-Check ([bool]$hint) "$Name other-agent rows explain the new chat"
        }
    }
}

function Save-PickerCaptures([string]$Staging) {
    foreach ($mark in 'modes', 'models') {
        $prefix = if ($mark -eq 'modes') { 'permission-modes' } else { 'model-picker' }
        foreach ($theme in 'dark', 'light', 'high-contrast') {
            $name = "$prefix-$theme-wide"
            $tree = Read-PickerCheckpoint $Staging $name 'rune-chat' $theme 'picker-claude' $mark -Snap
            Confirm-PickerContents $tree $name $mark $false
            Measure-PickerDescriptions $tree $name $theme
        }
        $name = "$prefix-codex-dark-wide"
        $tree = Read-PickerCheckpoint $Staging $name 'rune-chat-new' 'dark' 'picker-codex' $mark -Snap
        Confirm-PickerContents $tree $name $mark $true
        Measure-PickerDescriptions $tree $name 'dark'
    }
}

function Save-PickerKeyboard([string]$Staging) {
    $marks = @(
        @{ Mark = 'opened'; Key = 'design-mode-auto'; Open = $true }
        @{ Mark = 'arrow'; Key = 'design-mode-plan'; Open = $true }
        @{ Mark = 'selected'; Key = 'design-mode-picker'; Open = $false; Mode = 'Plan' }
        @{ Mark = 'cycled'; Key = 'design-mode-picker'; Open = $false; Mode = 'Auto' }
        @{ Mark = 'effort'; Key = 'design-effort-high'; Open = $true }
        @{ Mark = 'effort-changed'; Key = 'design-effort-xhigh'; Open = $true; Effort = 'XHigh' }
        @{ Mark = 'ultracode-off'; Key = 'design-ultracode'; Open = $true; Toggle = 'Off' }
        @{ Mark = 'ultracode-on'; Key = 'design-ultracode'; Open = $true; Toggle = 'On' }
        @{ Mark = 'closed'; Key = 'design-mode-picker'; Open = $false }
    )
    foreach ($checkpoint in $marks) {
        $name = "keyboard-picker-$($checkpoint.Mark)"
        $tree = Read-PickerCheckpoint $Staging $name 'rune-chat' 'dark' 'picker-keyboard' $checkpoint.Mark
        $focus = @($tree.elements | Where-Object { $_.focused -and $_.focusVisible })
        Confirm-Check (!$tree.warnings -and $focus.Count -eq 1 -and $focus[0].key -eq $checkpoint.Key -and
            (('design-composer-choices' -in $tree.elements.key) -eq $checkpoint.Open)) "$name expected menu state and visible focus"
        if ($checkpoint.Mode) {
            $trigger = $tree.elements | Where-Object key -eq 'design-mode-picker'
            Confirm-Check ($trigger.label -like "*$($checkpoint.Mode)*") "$name mode is $($checkpoint.Mode)"
        }
        if ($checkpoint.Effort) {
            $chip = $tree.elements | Where-Object key -eq 'design-model-picker'
            Confirm-Check ($chip.label -like "*$($checkpoint.Effort)*") "$name composer effort is $($checkpoint.Effort)"
        }
        if ($checkpoint.Toggle) {
            $item = $tree.elements | Where-Object key -eq 'design-ultracode'
            Confirm-Check ($item.description -eq $checkpoint.Toggle) "$name Ultracode is $($checkpoint.Toggle)"
        }
    }
}

function Save-PickerAgentSwitch([string]$Staging) {
    $before = Read-PickerCheckpoint $Staging 'picker-empty-before' 'rune-chat-new' 'dark' 'picker-codex' 'before-switch'
    $after = Read-PickerCheckpoint $Staging 'picker-empty-after' 'rune-chat-new' 'dark' 'picker-codex' 'switched'
    $beforeCount = @($before.elements.key -match '^design-session-row-\d+$').Count
    $afterCount = @($after.elements.key -match '^design-session-row-\d+$').Count
    $draft = $after.elements | Where-Object key -eq 'design-chat-tab'
    Confirm-Check (!$before.warnings -and !$after.warnings -and $beforeCount -gt 0 -and $beforeCount -eq $afterCount -and
        $draft.label -eq 'New Codex chat' -and $draft.description -like '*Codex*' -and
        'design-composer-choices' -notin $after.elements.key) 'picker switched the empty chat in place to Codex'

    $switched = Read-PickerCheckpoint $Staging 'picker-history-switched' 'rune-chat' 'dark' 'picker-codex' 'switched'
    $restored = Read-PickerCheckpoint $Staging 'picker-history-restored' 'rune-chat' 'dark' 'picker-codex' 'restored'
    $newTab = $switched.elements | Where-Object key -eq 'design-chat-tab'
    $oldTab = $switched.elements | Where-Object key -eq 'design-session-tab-0'
    $oldTranscript = $restored.elements | Where-Object { $_.text -like 'The export downloads an empty file after a retry.*' }
    $restoredTab = $restored.elements | Where-Object key -eq 'design-chat-tab'
    Confirm-Check (!$switched.warnings -and !$restored.warnings -and
        $newTab.label -eq 'New Codex chat' -and $oldTab.label -eq 'Preserve exports after retry' -and
        $restoredTab.label -eq $oldTab.label -and [bool]$oldTranscript) 'picker starts a new Codex chat and preserves the original Claude transcript'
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
    if ($Group -in 'All', 'Required') {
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
        if ($Group -ne 'Matrix') {
            Save-PickerCaptures $staging
            Save-PickerKeyboard $staging
            Save-PickerAgentSwitch $staging
        }
        if ($Group -ne 'Pickers') {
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
    }
} catch {
    Write-CheckLog "FAIL $_"
    $script:failed = $true
} finally {
    Confirm-Check ((Get-FileHash Cargo.lock).Hash -eq $lockHash) 'Cargo.lock unchanged'
}
if ($script:failed) { exit 1 }
