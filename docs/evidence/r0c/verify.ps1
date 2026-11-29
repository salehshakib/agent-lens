# Run from the repository root with the locked Windows MSVC dependencies cached.
param(
    [ValidateSet('All', 'Required', 'Fixtures')]
    [string]$Group = 'All',
    [string]$Log = 'docs/evidence/r0c/checks.txt'
)

$ErrorActionPreference = 'Stop'
$env:CARGO_NET_OFFLINE = 'true'
$env:CARGO_TERM_COLOR = 'never'
$script:failed = $false
Set-Content -LiteralPath $Log -Value 'Agent Lens R0C verification'

function Write-CheckLog([string]$Line) {
    Add-Content -LiteralPath $Log -Value $Line
    Write-Host $Line
}

function Invoke-Check([string]$Program, [string[]]$Arguments, [int]$ExpectedExit = 0,
        [string]$ExpectedOutput = '') {
    $display = $Arguments | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }
    Write-CheckLog ""
    Write-CheckLog ("> $Program " + ($display -join ' '))
    $ErrorActionPreference = 'Continue'
    $output = @(& $Program @Arguments 2>&1 | ForEach-Object { $_.ToString() })
    $result = $LASTEXITCODE
    foreach ($line in $output) { Write-CheckLog $line }
    Write-CheckLog "exit $result"
    if ($result -ne $ExpectedExit -or
            ($ExpectedOutput -and (($output -join "`n") -notmatch $ExpectedOutput))) {
        Write-CheckLog "FAIL expected exit $ExpectedExit and output matching '$ExpectedOutput'"
        $script:failed = $true
        return $false
    }
    return $true
}

function Confirm-Check([bool]$Condition, [string]$Description) {
    if ($Condition) {
        Write-CheckLog "PASS $Description"
    } else {
        Write-CheckLog "FAIL $Description"
        $script:failed = $true
    }
}

$lockHash = (Get-FileHash Cargo.lock).Hash
Write-CheckLog "Initial Cargo.lock SHA-256 $lockHash"
if ($Group -in 'All', 'Required') {
    $null = Invoke-Check 'cargo' @('fmt', '--all', '--', '--check')
    $null = Invoke-Check 'cargo' @('clippy', '--workspace', '--all-targets', '--offline', '--', '-D', 'warnings')
    $null = Invoke-Check 'cargo' @('test', '--workspace', '--offline')
    $null = Invoke-Check 'cargo' @('build', '--workspace', '--offline', '--locked')
    $release = Invoke-Check 'cargo' @('build', '--workspace', '--offline', '--locked', '--release')
    $null = Invoke-Check 'powershell.exe' @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
        '-File', 'scripts/check-rust.ps1', '-DependenciesOnly')

    if ($release) {
        $out = Join-Path 'target' ("r0c-release-" + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $out | Out-Null
        foreach ($flag in 'tree', 'snap', 'script', 'trace') {
            $path = Join-Path $out "$flag.out"
            $null = Invoke-Check 'target/release/agent-lens.exe' @("--$flag", $path) 2 'command-line tooling requires the dev-fixtures feature'
            Confirm-Check (!(Test-Path -LiteralPath $path)) "release --$flag created no artifact"
        }
        foreach ($example in 'agent-lens:r0b-verify', 'agent-lens:r0c-verify', 'agent-lens-runtime:r0b-worker') {
            $crate, $name = $example.Split(':')
            $null = Invoke-Check 'cargo' @('build', '--release', '--offline', '--locked', '-p', $crate,
                '--example', $name) 101 'requires the features:.*dev-fixtures'
        }
    }
}

if ($Group -in 'All', 'Fixtures') {
    $null = Invoke-Check 'cargo' @('clippy', '--workspace', '--all-targets', '--all-features', '--offline',
        '--locked', '--', '-D', 'warnings')
    $null = Invoke-Check 'cargo' @('run', '--offline', '--locked', '-p', 'agent-lens',
        '--features', 'dev-fixtures', '--example', 'r0c-verify')
    $built = Invoke-Check 'cargo' @('build', '--offline', '--locked', '-p', 'agent-lens', '--features', 'dev-fixtures')
    if ($built) {
        $out = Join-Path 'target' ("r0c-fixture-" + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $out | Out-Null
        $scriptPath = 'docs/evidence/r0a/navigation.json'
        Write-CheckLog "Platform $([System.Environment]::OSVersion.VersionString) x64"
        Write-CheckLog "Fixture script SHA-256 $((Get-FileHash $scriptPath).Hash)"
        $env:RUNE_GPU_LOG = '1'
        $env:RUNE_PERF = '0'
        $common = @('--scene', 'fresh', '--size', '420x760', '--scale', '1', '--theme', 'dark',
            '--fps', '60', '--script', $scriptPath, '--at', 'mark:returned')
        $first = Join-Path $out 'navigation-1.json'
        $second = Join-Path $out 'navigation-2.json'
        $firstOk = Invoke-Check 'target/debug/agent-lens.exe' ($common + @('--tree', $first))
        $secondOk = Invoke-Check 'target/debug/agent-lens.exe' ($common + @('--tree', $second))
        if ($firstOk -and $secondOk) {
            $firstHash = (Get-FileHash $first).Hash
            $secondHash = (Get-FileHash $second).Hash
            Write-CheckLog "Tree SHA-256 $firstHash"
            Write-CheckLog "Tree SHA-256 $secondHash"
            Confirm-Check ($firstHash -eq $secondHash) 'both semantic trees are byte-identical'
            $tree = Get-Content -LiteralPath $first -Raw -Encoding utf8
            foreach ($key in 'projects-trigger', 'agents-trigger', 'export-tool', 'composer') {
                Confirm-Check ($tree.Contains('"' + $key + '"')) "semantic tree contains the stable key $key"
            }
        }
    }
}

Confirm-Check ((Get-FileHash Cargo.lock).Hash -eq $lockHash) 'Cargo.lock unchanged'
if ($script:failed) { exit 1 }
