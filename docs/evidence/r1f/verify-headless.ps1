# Run from the worktree root with agent-lens and r1e-desktop-verify built with dev-fixtures.
param(
    [ValidateSet('Replay', 'Capture')]
    [string]$Mode = 'Replay',
    [string]$OutDir = 'docs/evidence/r1f',
    [string[]]$Filter = @('*')
)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path $target 'debug/agent-lens.exe'
$seed = Join-Path $target 'debug/examples/r1e-desktop-verify.exe'
foreach ($binary in $exe, $seed) {
    if (!(Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw 'Build agent-lens and r1e-desktop-verify offline with --features dev-fixtures first.'
    }
}

$work = Join-Path $target ('r1f-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
$catalog = Join-Path $work 'catalog'
$welcome = Join-Path $work 'welcome'
New-Item -ItemType Directory -Path $work, $welcome | Out-Null
$env:CLAUDE_CONFIG_DIR = Join-Path $welcome 'claude-home'
$env:CODEX_HOME = Join-Path $welcome 'codex-home'
$env:RUNE_CREDENTIALS = 'memory'
$env:RUNE_PERF = '0'

& $seed --seed-launch $catalog
if ($LASTEXITCODE -ne 0) { throw 'Could not seed the disposable catalog.' }
Copy-Item -LiteralPath (Join-Path $catalog 'claude-home'), (Join-Path $catalog 'codex-home') -Destination $welcome -Recurse

function Tap([double]$Time, [string]$Key) {
    @{ t = $Time; type = 'tap'; key = $Key; wait_s = 8 }
}

function Key([double]$Time, [string]$Name) {
    @{ t = $Time; type = 'key'; name = $Name }
}

function Check([bool]$Pass, [string]$Description) {
    if (!$Pass) { throw "FAIL $Description" }
    Write-Host "PASS $Description"
}

function Has($Tree, [string]$Key) {
    $Key -in $Tree.elements.key
}

function HasText($Tree, [string]$Value) {
    @($Tree.elements | Where-Object { $_.text -like "*$Value*" -or $_.label -like "*$Value*" }).Count -gt 0
}

function Focused($Tree, [string]$Key) {
    @($Tree.elements | Where-Object { $_.key -eq $Key -and $_.focused -and $_.focusVisible }).Count -eq 1
}

function ReadKey($Tree, [string]$Pattern, [string]$Label = '*') {
    $nodes = @($Tree.elements | Where-Object { $_.key -like $Pattern -and $_.label -like $Label })
    if ($nodes.Count -ne 1) { throw "Expected one element matching $Pattern / $Label, found $($nodes.Count)." }
    $nodes[0].key
}

function View(
    [string]$Name, [string]$Storage, [array]$Events = @(),
    [string]$Size = '1440x900', [string]$Appearance = 'dark', [string]$Snap,
    [switch]$ApproveFixtureProject
) {
    $env:RUNE_INCREASE_CONTRAST = if ($Appearance -eq 'high-contrast') { '1' } else { $null }
    $env:RUNE_CONTRAST = $null
    $theme = if ($Appearance -eq 'light') { 'light' } else { 'dark' }
    $json = Join-Path $work "$Name.json"
    $argsForRune = @('--r1c-launch', $Storage)
    if ($ApproveFixtureProject) { $argsForRune += '--r1f-fixture-project' }
    $argsForRune += @('--size', $Size, '--theme', $theme, '--scale', '1', '--tree', $json)
    if ($Events.Count) {
        $script = Join-Path $work "$Name-script.json"
        $withMark = $Events + @{ t = $Events[-1].t + 0.65; type = 'mark'; name = 'end' }
        [IO.File]::WriteAllText($script, (ConvertTo-Json -InputObject $withMark -Depth 8))
        $argsForRune += @('--fps', '60', '--script', $script, '--at', 'mark:end')
    }
    if ($Snap) { $argsForRune += @('--snap', $Snap) }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $output = & $exe @argsForRune
    $exit = $LASTEXITCODE
    $snapArg = if ($Snap -and $Name -eq 'chat-dark-wide') { " --snap $Snap" } elseif ($Snap) { " --snap <disposable>/$Name.png" } else { '' }
    $projectArg = if ($ApproveFixtureProject) { ' --r1f-fixture-project' } else { '' }
    Write-Host "TREE $Name exit $exit ($($clock.ElapsedMilliseconds) ms) --r1c-launch <disposable>$projectArg --size $Size --theme $theme$snapArg"
    if ($exit -ne 0 -or $output -notcontains 'PASS regular executable joined the observation worker, runtime and storage') {
        $output | Write-Host
        throw "Regular executable replay failed for $Name."
    }
    $tree = Get-Content -LiteralPath $json -Encoding UTF8 -Raw | ConvertFrom-Json
    $width, $height = $Size -split 'x'
    if ($tree.viewport[0] -ne [int]$width -or $tree.viewport[1] -ne [int]$height -or
        $tree.dark_system -ne ($theme -eq 'dark') -or
        ($Appearance -eq 'high-contrast' -and !($tree.elements.fill -contains '#000000ff'))) {
        throw "Unexpected viewport or appearance in $Name."
    }
    return $tree
}

$initial = View 'catalog' $catalog
$session = ReadKey $initial 'r1c-project-session-*' 'Fix export flow'
$otherTab = ReadKey $initial 'r1f-tab-*' 'Review export tests'
$chatTab = ReadKey $initial 'r1f-tab-*' 'Fix export flow'
$chat = @((Tap 0.2 $session))
$narrowChat = @((Tap 0.2 'r1c-projects'), (Tap 0.7 $session))

$menu = @((Tap 0.2 'r1e-project-settings'))
$sources = $menu + (Tap 0.65 'r1f-popup-sources')

function Child-Path {
    $main = View 'main-child-link' $catalog $chat
    $subLink = ReadKey $main 'r1c-linked-agent-*' 'sub-1'
    $childEvents = $chat + (Tap 0.85 $subLink)
    $childView = View 'first-child-link' $catalog $childEvents
    $nestedLink = ReadKey $childView 'r1c-linked-agent-*' 'sub-2'
    return @{
        Child = $childEvents
        Nested = ($childEvents + (Tap 1.45 $nestedLink))
        SubLink = $subLink
        NestedLink = $nestedLink
    }
}

if ($Mode -eq 'Replay') {
    $first = View 'first-run' $welcome
    Check ((Has $first 'r1f-welcome-card') -and (HasText $first 'Claude Code About 2 sessions') -and
        (HasText $first 'Codex About 2 sessions') -and !(HasText $first 'Fix export flow')) (
        'first run estimates both fixture catalogs before observing their sessions'
    )
    $outside = Join-Path $work 'without-approved-homes'
    New-Item -ItemType Directory -Path $outside | Out-Null
    $isolated = View 'isolated-default-resolver' $outside
    Check ((Has $isolated 'r1f-welcome-card') -and !(Has $isolated 'r1f-approve-detected')) (
        'an isolated launch ignores override homes outside its own storage base'
    )

    $dismissed = View 'not-now' $welcome @((Tap 0.2 'r1f-not-now'))
    Check (!(Has $dismissed 'r1f-welcome-card') -and !(HasText $dismissed 'Fix export flow')) (
        'Not now dismisses the welcome without starting observation'
    )
    $reopened = View 'not-now-restart' $welcome
    Check (Has $reopened 'r1f-welcome-card') 'Not now leaves both folders unapproved after restart'

    $approved = View 'approve-detected' $welcome @((Tap 0.2 'r1f-approve-detected'))
    Check (!(Has $approved 'r1f-welcome-card') -and (HasText $approved 'Fix export flow') -and
        (HasText $approved 'Codex session')) 'Show my sessions starts both approved catalogs in the same launch'
    $approvedAgain = View 'approve-restart' $welcome
    Check ((HasText $approvedAgain 'Fix export flow') -and (HasText $approvedAgain 'Codex session')) (
        'both retained approvals reopen their catalogs after restart'
    )

    $custom = Join-Path $work 'custom'
    $customPath = Join-Path $custom 'fixture-claude'
    New-Item -ItemType Directory -Path $custom | Out-Null
    Copy-Item -LiteralPath (Join-Path $catalog 'claude-home') -Destination $customPath -Recurse
    $env:CLAUDE_CONFIG_DIR = Join-Path $custom 'no-default-claude'
    $env:CODEX_HOME = Join-Path $custom 'no-default-codex'
    $customForm = @((Tap 0.2 'r1f-choose-folder'))
    $form = View 'choose-folder' $custom $customForm
    Check ((Focused $form 'r1f-custom-path') -and !(Has $form 'r1f-approve-detected')) (
        'Choose another folder focuses the editable path with no default source available'
    )
    $customAdded = View 'approve-custom' $custom ($customForm + @(
        @{ t = 0.7; paste = $customPath },
        (Tap 1.0 'r1f-custom-approve')
    ))
    Check ((HasText $customAdded 'Fix export flow') -and !(HasText $customAdded 'Codex session') -and
        !(Has $customAdded 'r1f-welcome-card')) 'a custom approval observes only its selected provider history'

    $settings = @((Tap 0.2 'r1e-project-settings'), (Tap 0.55 'r1f-popup-settings'))
    $customSettings = View 'custom-settings' $custom $settings
    $remove = ReadKey $customSettings 'r1f-remove-folder-*' 'Remove'
    Check ((Has $customSettings 'r1f-settings-approved-folders') -and (HasText $customSettings 'Fix export flow')) (
        'Settings lists the retained custom approval after restart'
    )
    $removed = View 'remove-folder' $custom ($settings + (Tap 0.8 $remove))
    Check (!(Has $removed $remove) -and !(HasText $removed 'Fix export flow')) (
        'Remove clears the approval and stops observation in the same launch'
    )
    $removedAgain = View 'remove-restart' $custom
    Check ((Has $removedAgain 'r1f-welcome-card') -and !(HasText $removedAgain 'Fix export flow')) (
        'removal remains effective after restart'
    )

    Check ((Has $initial 'r1c-project-sidebar') -and (Has $initial $session) -and (Has $initial $otherTab)) (
        'sidebar rows and title-bar tabs render from the saved catalog'
    )
    $transcript = View 'session-open' $catalog $chat
    Check ((Has $transcript 'r1c-chat-scroll') -and (HasText $transcript 'Turn completed') -and
        (HasText $transcript 'Chat arrives in R2')) 'opening a session renders its transcript and read-only composer'
    $switched = View 'tab-switch' $catalog ($chat + (Tap 0.8 $otherTab))
    Check (HasText $switched 'Reviewed the download tests.') 'a title-bar tab switches to the exact second transcript'
    $collapsed = View 'sidebar-collapsed' $catalog ($chat + (Tap 0.8 'r1c-projects'))
    Check (!(Has $collapsed 'r1c-project-sidebar') -and (Has $collapsed $chatTab) -and
        (HasText $collapsed 'Turn completed')) 'wide sidebar collapse preserves tabs and selected transcript'

    $drawerKeys = @((Key 0.2 'Tab'), (Key 0.7 'Enter'))
    $drawer = View 'keyboard-drawer' $catalog $drawerKeys '420x760'
    Check ((Has $drawer 'r1c-projects-drawer') -and (Focused $drawer 'r1c-projects-close')) (
        'keyboard activation opens the narrow drawer with visible focus'
    )
    $drawerClosed = View 'keyboard-drawer-close' $catalog ($drawerKeys + (Key 1.3 'Escape')) '420x760'
    Check (!(Has $drawerClosed 'r1c-projects-drawer') -and (Focused $drawerClosed 'r1c-projects')) (
        'Escape closes the narrow drawer and restores focus to its trigger'
    )

    $files = $chat + (Tap 0.8 'r1f-split')
    $filesView = View 'files-changed' $catalog $files
    Check ((Has $filesView 'r1f-workspace-view') -and (HasText $filesView 'export.rs') -and
        (HasText $filesView 'Diff unavailable') -and (HasText $filesView 'approved project')) (
        'right pane identifies the observed edit and explains the separate project approval required for its diff'
    )
    $fixtureDiff = View 'files-approved-project' $catalog $files -ApproveFixtureProject
    Check ((HasText $fixtureDiff 'pub fn run() {}') -and (HasText $fixtureDiff 'pub fn run() { let _ = 1; }')) (
        'the approved disposable project shows the original and added recorded hunk in the regular app'
    )
    $terminal = View 'terminal' $catalog ($files + (Tap 1.3 'r1f-workspace-terminal'))
    Check ((Has $terminal 'r1f-terminal-output') -and (HasText $terminal '$ ')) (
        'Terminal projects recorded shell calls and provides bounded evidence actions'
    )
    $paneClosed = View 'files-close' $catalog ($files + (Tap 1.3 'r1f-split'))
    Check (!(Has $paneClosed 'r1f-workspace-view') -and (HasText $paneClosed 'Turn completed')) (
        'closing the right pane preserves the selected transcript'
    )
    $narrowFiles = $narrowChat + (Tap 1.3 'r1f-split')
    $narrowFilesView = View 'files-narrow' $catalog $narrowFiles '420x760'
    Check ((Has $narrowFilesView 'r1f-workspace-view') -and !(Has $narrowFilesView 'r1c-chat-scroll') -and
        (Focused $narrowFilesView 'r1f-workspace-files')) 'narrow Files opens as a dedicated pane and focuses its tab'
    $backToChat = View 'files-narrow-return' $catalog ($narrowFiles + (Tap 1.8 'r1f-review-switch')) '420x760'
    Check ((Has $backToChat 'r1c-chat-scroll') -and !(Has $backToChat 'r1f-workspace-view') -and
        (Focused $backToChat 'r1f-split')) 'narrow pane switch returns to the selected chat with focus restored'
    $links = @($transcript.elements | Where-Object { $_.key -like 'r1c-project-session-*' })
    Check ($links.Count -eq 2 -and !(@($links.label) -contains 'Codex session')) 'sidebar shows only the two top-level sessions after the approved transcripts are projected'
    $popup = View 'footer-settings-popup' $catalog $menu
    Check ((Has $popup 'r1f-settings-popup') -and (Focused $popup 'r1c-project-usage') -and
        (Has $popup 'r1c-project-tasks') -and (Has $popup 'r1e-project-accounts') -and
        (Has $popup 'r1f-popup-settings') -and (Has $popup 'r1f-popup-sources')) 'Settings popup lists all five routes and focuses its first item'
    $keyboardMenu = View 'footer-settings-keyboard' $catalog ($menu + (Key 0.65 'Tab'))
    Check (Focused $keyboardMenu 'r1c-project-tasks') 'Tab moves to the next Settings popup route'
    $dismiss = View 'footer-settings-escape' $catalog ($menu + (Key 0.65 'Escape'))
    Check (!(Has $dismiss 'r1f-settings-popup') -and (Focused $dismiss 'r1e-project-settings')) 'Escape dismisses the Settings popup and restores button focus'
    $outside = View 'footer-settings-outside' $catalog ($menu + @{ t = 0.65; type = 'click'; x = 1100; y = 540 })
    Check (!(Has $outside 'r1f-settings-popup') -and (Focused $outside 'r1e-project-settings')) 'clicking outside the Settings popup restores button focus'
    $sourceView = View 'footer-sources' $catalog $sources
    Check ((Focused $sourceView 'r1f-settings-sources-heading') -and (HasText $sourceView 'Presence*Missing')) 'Sources opens the existing coverage section'
    $path = Child-Path
    $preview = View 'child-transcript' $catalog $path.Child
    Check ((Has $preview 'r1f-child-modal') -and (Has $preview 'r1c-chat-scroll') -and (HasText $preview 'Inspect exports')) 'child link opens the recorded transcript over the main chat'
    $deep = View 'nested-child-transcript' $catalog $path.Nested
    Check ((Has $deep 'r1f-child-ancestor-1') -and (HasText $deep 'The retry preserves the attachment.')) 'nested child opens in the same modal with its breadcrumb and transcript'
    $childBack = View 'child-modal-escape' $catalog ($path.Nested + (Key 2.05 'Escape'))
    Check ((Has $childBack 'r1f-child-modal') -and (Focused $childBack $path.NestedLink)) 'Escape steps back one modal level and restores the nested link focus'
    $childClosed = View 'child-modal-close' $catalog ($path.Nested + (Key 2.05 'Escape') + (Key 2.55 'Escape'))
    Check (!(Has $childClosed 'r1f-child-modal') -and (Focused $childClosed $path.SubLink)) 'Escape closes the first level and restores the spawning link focus'
    $childFull = View 'child-full-session' $catalog ($path.Nested + (Tap 2.05 'r1f-child-full'))
    Check (!(Has $childFull 'r1f-child-modal') -and (Has $childFull 'r1e-header-open-parent') -and
        (HasText $childFull 'The retry preserves the attachment.')) 'Open as full session promotes the current child with parent navigation'
    Write-Host 'PASS R1F regular executable fixture replay'
    exit 0
}

Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

function Save-Comparison([string]$Reference, [string]$Actual, [string]$Name, [string]$ReferenceLabel = 'R1U') {
    $left = [Drawing.Image]::FromFile((Resolve-Path -LiteralPath $Reference).Path)
    $right = [Drawing.Image]::FromFile((Resolve-Path -LiteralPath $Actual).Path)
    $gutter = 12
    $top = 36
    $rightX = $left.Width + 2 * $gutter
    $width = $rightX + $right.Width + $gutter
    $height = $top + [Math]::Max($left.Height, $right.Height) + $gutter
    $sheet = [Drawing.Bitmap]::new($width, $height)
    $graphics = [Drawing.Graphics]::FromImage($sheet)
    $font = [Drawing.Font]::new('Segoe UI', 14, [Drawing.GraphicsUnit]::Pixel)
    try {
        $graphics.Clear([Drawing.Color]::FromArgb(26, 26, 26))
        $graphics.DrawString($ReferenceLabel, $font, [Drawing.Brushes]::White, $gutter, 9)
        $graphics.DrawString('R1F regular executable', $font, [Drawing.Brushes]::White, $rightX, 9)
        $graphics.DrawImageUnscaled($left, $gutter, $top)
        $graphics.DrawImageUnscaled($right, $rightX, $top)
        $sheet.Save((Join-Path (Resolve-Path -LiteralPath $OutDir).Path "compare-$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $font.Dispose()
        $graphics.Dispose()
        $sheet.Dispose()
        $right.Dispose()
        $left.Dispose()
    }
}

function DesignReference(
    [string]$Name, [string]$Scene, [string]$Size, [string]$Appearance,
    [array]$Events, [string]$ExpectedKey, [switch]$ExpectAbsent
) {
    $path = Join-Path $work "$Name-reference.png"
    $treePath = Join-Path $work "$Name-reference.json"
    $scriptPath = Join-Path $work "$Name-reference-script.json"
    $eventsWithMark = $Events + @{ t = $Events[-1].t + 0.65; type = 'mark'; name = 'end' }
    [IO.File]::WriteAllText($scriptPath, (ConvertTo-Json -InputObject $eventsWithMark -Depth 8))
    $env:RUNE_INCREASE_CONTRAST = if ($Appearance -eq 'high-contrast') { '1' } else { $null }
    $theme = if ($Appearance -eq 'light') { 'light' } else { 'dark' }
    $output = & $exe --scene $Scene --size $Size --theme $theme --scale 1 --fps 60 `
        --script $scriptPath --at mark:end --tree $treePath --snap $path
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $path -PathType Leaf)) {
        $output | Write-Host
        throw "Design scene could not produce the $Name reference."
    }
    $tree = Get-Content -LiteralPath $treePath -Raw -Encoding UTF8 | ConvertFrom-Json
    $hasKey = Has $tree $ExpectedKey
    Check ($hasKey -ne $ExpectAbsent.IsPresent) "R1U scene reference for $Name"
    return $path
}

function Matches-Capture([string]$Name) {
    foreach ($pattern in $Filter) {
        if ($Name -like $pattern) { return $true }
    }
    return $false
}

function Capture(
    [string]$Name, [string]$Storage, [array]$Events, [string]$Size, [string]$Appearance,
    [string]$ExpectedKey, [string]$Reference, [string]$ReferenceLabel = 'R1U',
    [switch]$ApproveFixtureProject
) {
    if (!(Matches-Capture $Name)) { return }
    $snap = if ($Name -eq 'chat-dark-wide') { Join-Path $OutDir 'app-dark.png' } else { Join-Path $work "$Name.png" }
    $tree = View $Name $Storage $Events $Size $Appearance $snap -ApproveFixtureProject:$ApproveFixtureProject
    Check ((Has $tree $ExpectedKey) -and (Test-Path -LiteralPath $snap -PathType Leaf)) "capture $Name has $ExpectedKey"
    Save-Comparison $Reference $snap $Name $ReferenceLabel
}

$references = 'docs/evidence/r1u'
$matrix = @(
    @{ Appearance = 'dark'; Layout = 'wide'; Size = '1440x900' },
    @{ Appearance = 'light'; Layout = 'wide'; Size = '1440x900' },
    @{ Appearance = 'high-contrast'; Layout = 'wide'; Size = '1440x900' },
    @{ Appearance = 'dark'; Layout = 'narrow'; Size = '420x760' }
)

foreach ($frame in $matrix) {
    $appearance = $frame.Appearance
    $layout = $frame.Layout
    $size = $frame.Size
    $suffix = "$appearance-$layout"
    $chatReference = Join-Path $references "rune-chat-$suffix.png"
    $changesReference = Join-Path $references "rune-changes-$suffix.png"
    $openChat = @(if ($layout -eq 'wide') { $chat } else { $narrowChat })
    $sidebarOpen = if ($layout -eq 'wide') { $openChat } else { $openChat + (Tap 1.2 'r1c-projects') }
    $sidebarClosed = if ($layout -eq 'wide') { $openChat + (Tap 1.2 'r1c-projects') } else { $openChat }
    $sidebarKey = if ($layout -eq 'wide') { 'r1c-project-sidebar' } else { 'r1c-projects-drawer' }
    $files = $openChat + (Tap 1.3 'r1f-split')
    $agents = $openChat + @((Tap 1.3 'r1c-views'), (Tap 1.8 'r1c-view-agents'))
    $usage = $openChat + @(
        (Tap 1.3 'r1c-views'), (Tap 1.8 'r1c-view-usage'),
        (Tap 2.3 'r1d-filter-day'), (Tap 2.6 'r1d-filter-day'), (Tap 2.9 'r1d-filter-day')
    )

    Capture "welcome-$suffix" $welcome @() $size $appearance 'r1f-welcome-card' $chatReference 'R1U chat shell'
    $openReference = $chatReference
    if ($layout -eq 'narrow' -and (Matches-Capture "sidebar-open-$suffix")) {
        $openReference = DesignReference "sidebar-open-$suffix" 'rune-chat' $size $appearance @(
            (Tap 0.2 'design-projects-trigger')
        ) 'design-projects-drawer'
    }
    Capture "sidebar-open-$suffix" $catalog $sidebarOpen $size $appearance $sidebarKey $openReference
    $collapsedReference = if ($suffix -eq 'dark-wide') {
        Join-Path $references 'preview-chat-dark-wide-collapsed.png'
    } elseif ($layout -eq 'wide' -and (Matches-Capture "sidebar-collapsed-$suffix")) {
        DesignReference "sidebar-collapsed-$suffix" 'rune-chat' $size $appearance @(
            (Tap 0.2 'design-projects-trigger')
        ) 'design-sidebar' -ExpectAbsent
    } else { $chatReference }
    Capture "sidebar-collapsed-$suffix" $catalog $sidebarClosed $size $appearance 'r1c-chat-scroll' $collapsedReference
    Capture "chat-$suffix" $catalog $openChat $size $appearance 'r1c-chat-scroll' $chatReference
    Capture "files-changed-$suffix" $catalog $files $size $appearance 'r1f-workspace-view' $changesReference -ApproveFixtureProject
    Capture "agent-map-$suffix" $catalog $agents $size $appearance 'r1c-agent-map' (Join-Path $references "rune-agents-$suffix.png")
    Capture "usage-$suffix" $catalog $usage $size $appearance 'r1d-usage' (Join-Path $references "rune-usage-$suffix.png")
}

if (Matches-Capture 'terminal-dark-wide') {
    $terminalReference = DesignReference 'terminal-dark-wide' 'rune-changes' '1440x900' 'dark' @(
        (Tap 0.2 'design-workspace-terminal')
    ) 'design-terminal-output'
    Capture 'terminal-dark-wide' $catalog ($chat + @(
        (Tap 0.8 'r1f-split'), (Tap 1.3 'r1f-workspace-terminal')
    )) '1440x900' 'dark' 'r1f-terminal-output' $terminalReference
}
Capture 'projects-dark-wide' $catalog @((Tap 0.2 'r1f-nav-home')) '1440x900' 'dark' 'r1f-all-projects' (Join-Path $references 'rune-projects-dark-wide.png')
if (Matches-Capture 'search-dark-wide') {
    $searchReference = DesignReference 'search-dark-wide' 'rune-chat' '1440x900' 'dark' @(
        (Tap 0.2 'design-search-trigger')
    ) 'design-session-search'
    Capture 'search-dark-wide' $catalog @((Tap 0.2 'r1f-search-trigger')) '1440x900' 'dark' 'r1f-search-popover' $searchReference
}
Capture 'settings-dark-wide' $catalog $sources '1440x900' 'dark' 'r1f-settings-sources-heading' 'docs/evidence/r1e/settings-dark.png' 'R1E Settings'
Capture 'accounts-dark-wide' $catalog ($menu + (Tap 0.65 'r1e-project-accounts')) '1440x900' 'dark' 'r1e-accounts' 'docs/evidence/r1e/accounts-dark.png' 'R1E Accounts'
Capture 'custom-folder-dark-wide' $welcome @((Tap 0.2 'r1f-choose-folder')) '1440x900' 'dark' 'r1f-custom-folder-form' (Join-Path $references 'rune-chat-dark-wide.png') 'R1U chat shell'
Capture 'timeline-dark-wide' $catalog ($chat + @(
    (Tap 0.8 'r1c-views'), (Tap 1.3 'r1c-view-timeline'), (Tap 1.8 'r1e-timeline-signals')
)) '1440x900' 'dark' 'r1c-timeline-scroll' 'docs/evidence/r1e/timeline-signals-dark.png' 'R1E Timeline'
function Capture-Standalone([string]$Name, [array]$Events, [string]$ExpectedKey) {
    if (!(Matches-Capture $Name)) { return }
    $snap = Join-Path $OutDir "$Name.png"
    $tree = View $Name $catalog $Events '1440x900' 'dark' $snap
    Check ((Has $tree $ExpectedKey) -and (Test-Path -LiteralPath $snap -PathType Leaf)) "capture $Name has $ExpectedKey"
}

Capture-Standalone 'settings-popup-dark' $menu 'r1f-settings-popup'
if ((Matches-Capture 'child-modal-dark') -or (Matches-Capture 'child-modal-nested-dark')) {
    $path = Child-Path
    Capture-Standalone 'child-modal-dark' $path.Child 'r1f-child-modal'
    Capture-Standalone 'child-modal-nested-dark' $path.Nested 'r1f-child-ancestor-1'
}
Write-Host 'PASS R1F regular executable comparison captures'
