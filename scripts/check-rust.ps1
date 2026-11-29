param(
    [switch]$DependenciesOnly
)

$ErrorActionPreference = 'Stop'
$allowed = @{
    'agent-lens'          = @('agent-lens-runtime', 'agent-lens-storage', 'agent-lens-ui')
    'agent-lens-platform' = @()
    'agent-lens-runtime'  = @('agent-lens-platform', 'agent-lens-storage')
    'agent-lens-storage'  = @()
    'agent-lens-ui'       = @('agent-lens-runtime')
}

function Invoke-CargoCheck {
    param([string[]]$Arguments)

    Write-Output "cargo $($Arguments -join ' ')"
    & cargo @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo check failed with exit code $LASTEXITCODE."
    }
}

Push-Location (Join-Path $PSScriptRoot '..')
try {
    $metadata = & cargo metadata --format-version 1 --no-deps --offline --locked
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo metadata failed with exit code $LASTEXITCODE."
    }
    $workspace = $metadata | ConvertFrom-Json
    foreach ($package in $workspace.packages) {
        if (-not $allowed.ContainsKey($package.name)) {
            throw "Define dependency directions for $($package.name)."
        }
        foreach ($dependency in ($package.dependencies | Where-Object path)) {
            if ($dependency.name -notin $allowed[$package.name]) {
                $kind = if ($dependency.kind) { $dependency.kind } else { 'normal' }
                throw "Disallowed ${kind} dependency $($package.name) -> $($dependency.name)."
            }
        }
    }
    Write-Output 'Workspace dependency directions passed.'

    if (-not $DependenciesOnly) {
        Invoke-CargoCheck @('fmt', '--all', '--', '--check')
        Invoke-CargoCheck @('clippy', '--workspace', '--all-targets', '--all-features', '--offline', '--locked', '--', '-D', 'warnings')
        Invoke-CargoCheck @('build', '--workspace', '--offline', '--locked')
    }
}
finally {
    Pop-Location
}
