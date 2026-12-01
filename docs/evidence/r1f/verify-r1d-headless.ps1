param([string]$Exe)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
if (!$Exe) { $Exe = Join-Path $target 'debug/examples/r1d-desktop-verify.exe' }

$original = Join-Path $PSScriptRoot '../r1d/verify-headless.ps1'
$script = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $original).Path)
$old = '(Contains $private ''Private model'')'
$current = '(Contains $private ''Model hidden'')'
if ([regex]::Matches($script, [regex]::Escape($old)).Count -ne 1) {
    throw 'The R1D Private display assertion has changed. Verify the original replay directly.'
}

$copy = Join-Path $target ('r1f-r1d-headless-' + [guid]::NewGuid().ToString('N') + '.ps1')
[IO.File]::WriteAllText([IO.Path]::GetFullPath($copy), $script.Replace($old, $current))
try {
    Write-Output 'R1D compatibility replay substitutes only the Private display label replaced by R1E.'
    powershell -NoProfile -ExecutionPolicy Bypass -File $copy -Exe $Exe
    exit $LASTEXITCODE
} finally {
    Remove-Item -LiteralPath $copy
}
