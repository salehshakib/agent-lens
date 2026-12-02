param([string]$Exe)

$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
if (!$Exe) { $Exe = Join-Path $target 'debug/examples/r1c-verify.exe' }

$original = Join-Path $PSScriptRoot '../r1c/verify-headless.ps1'
$script = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $original).Path)
$old = 'Confirm ((Has $usage ''r1c-usage'') -and (Contains $usage ''Usage totals unavailable''))'
$current = 'Confirm ((Has $usage ''r1d-usage'') -and (Contains $usage ''Unavailable (no recorded request for this scope)''))'
if ([regex]::Matches($script, [regex]::Escape($old)).Count -ne 1) {
    throw 'The R1C Usage assertion has changed. Verify the original replay directly.'
}

$copy = Join-Path $target ('r1f-r1c-headless-' + [guid]::NewGuid().ToString('N') + '.ps1')
[IO.File]::WriteAllText([IO.Path]::GetFullPath($copy), $script.Replace($old, $current))
try {
    Write-Output 'R1C compatibility replay substitutes only the Usage key and unavailable message replaced by R1D.'
    powershell -NoProfile -ExecutionPolicy Bypass -File $copy -Exe $Exe
    exit $LASTEXITCODE
} finally {
    Remove-Item -LiteralPath $copy
}
