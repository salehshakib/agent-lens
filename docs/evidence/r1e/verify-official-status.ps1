# Operator-only. Pass a known official native executable. Terminal output stays in its own console.
param(
    [Parameter(Mandatory)] [ValidateSet('claude', 'codex')] [string]$Provider,
    [Parameter(Mandatory)] [string]$Executable
)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$harness = Join-Path $target 'debug/examples/r1e-desktop-verify.exe'
if (!(Test-Path -LiteralPath $harness -PathType Leaf)) {
    throw 'Build r1e-desktop-verify offline with --features dev-fixtures first.'
}
$native = Get-Item -LiteralPath $Executable
if ($native.PSIsContainer -or $native.Extension -ne '.exe') { throw 'Supply a native .exe path.' }
$root = Join-Path ([IO.Path]::GetTempPath()) ('agent-lens-r1e-status-' + [guid]::NewGuid().ToString('N'))
$profileDir = Join-Path $root 'provider-home'
$neutralDir = Join-Path $root 'neutral'
New-Item -ItemType Directory -Path $profileDir, $neutralDir -Force | Out-Null
# This script runs in its own PowerShell process. Bind the status check to its new home.
Remove-Item Env:CLAUDE_CONFIG_DIR, Env:CODEX_HOME -ErrorAction SilentlyContinue
Write-Output "Disposable status root: $root"
& $harness --official-status-terminal $Provider $native.FullName $profileDir $neutralDir
exit $LASTEXITCODE
