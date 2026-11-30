param(
    [Parameter(Mandatory = $true)] [string] $CodexExe,
    [string] $GitBash = 'C:\Program Files\Git\bin\bash.exe'
)
$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
$target = Join-Path $workspace 'target'
$profile = Join-Path $target 'r1b-live-profile'
$codex = Get-Item -LiteralPath $CodexExe
$profileItem = Get-Item -LiteralPath $profile
if ($codex.Name -ine 'codex.exe' -or $codex.PSIsContainer) {
    throw 'Pass the full path to the installed native codex.exe.'
}
if (!$profileItem.PSIsContainer -or ($profileItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Expected a local disposable target/r1b-live-profile directory.'
}

Push-Location -LiteralPath $workspace
try {
    $env:CARGO_TARGET_DIR = $target
    cargo build --offline --locked -p agent-lens-runtime --example r1b-verify
    if ($LASTEXITCODE -ne 0) { throw 'R1B harness build failed.' }
} finally {
    Pop-Location
}

$run = Join-Path $target ('r1b-live-' + [guid]::NewGuid())
$project = Join-Path $run 'project'
$tasks = Join-Path $run 'tasks/sanitized/10000000-0000-4000-8000-000000000001/tasks'
$disposableHome = Join-Path $run 'home'
$env:APPDATA = Join-Path $disposableHome 'AppData/Roaming'
$env:LOCALAPPDATA = Join-Path $disposableHome 'AppData/Local'
New-Item -ItemType Directory -Path $project,$tasks,$env:APPDATA,$env:LOCALAPPDATA | Out-Null
$env:CODEX_HOME = $profile
$env:CLAUDE_CONFIG_DIR = Join-Path $run 'claude'
$env:HOME = $disposableHome
$env:USERPROFILE = $disposableHome
$env:OPENAI_API_KEY = $null
$env:BASH_ENV = $null
$env:ENV = $null
$env:R1B_CODEX_EXE = $codex.FullName
$env:R1B_REPLAY_EXE = Join-Path $target 'debug/examples/r1b-verify.exe'
$env:R1B_TASK_DIR = $tasks
$launcher = @'
set -euo pipefail
codex=$(cygpath -u "$R1B_CODEX_EXE")
relay=$(cygpath -u "$R1B_REPLAY_EXE")
tasks=$(cygpath -u "$R1B_TASK_DIR")
case "$1" in
  fresh)
    "$codex" exec --json --skip-git-repo-check --sandbox read-only -o fresh.txt 'Reply with R1B fresh.' \
      2>fresh.stderr | "$relay" --relay-startup fresh.jsonl >"$tasks/fresh.output"
    ;;
  resume)
    "$codex" exec resume "$2" --json --skip-git-repo-check --sandbox read-only -o resume.txt 'Reply with R1B resume.' \
      2>resume.stderr | "$relay" --relay-startup resume.jsonl "$2" >"$tasks/resume.output"
    ;;
  *) exit 2 ;;
esac
'@
$launchPath = (Join-Path $run 'launch.txt').Replace('\', '/')
[IO.File]::WriteAllText($launchPath, $launcher.Replace("`r`n", "`n") + "`n")
$intervals = [System.Collections.Generic.List[string]]::new()

function Invoke-R1BLaunch([string] $Role, [string] $Thread = '') {
    $intervals.Add([DateTime]::UtcNow.ToString('o'))
    & $GitBash --noprofile --norc $launchPath $Role $Thread
    if ($LASTEXITCODE -ne 0) { throw "Git Bash $Role failed ($LASTEXITCODE). See $project/$Role.stderr." }
    $intervals.Add([DateTime]::UtcNow.ToString('o'))
    $marker = [IO.File]::ReadAllText((Join-Path $tasks "$Role.output")).TrimEnd([char]13, [char]10)
    if ($marker -cnotmatch '^AGENT_LENS_CODEX_SESSION=([0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12})$') {
        throw "Expected one exact startup marker for $Role."
    }
    $Matches[1]
}

Push-Location -LiteralPath $project
try {
    $fresh = Invoke-R1BLaunch 'fresh'
    $resumed = Invoke-R1BLaunch 'resume' $fresh
    if ($fresh -ine $resumed) { throw 'Resume startup returned a different thread.' }
    [IO.File]::WriteAllLines((Join-Path $run 'intervals.txt'), $intervals)
    & $env:R1B_REPLAY_EXE --verify-live $run
    if ($LASTEXITCODE -ne 0) { throw "Startup attribution failed ($LASTEXITCODE)." }
} finally {
    Pop-Location
}
