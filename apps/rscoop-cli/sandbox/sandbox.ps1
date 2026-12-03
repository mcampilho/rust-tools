# The differential comparison of docs/rscoop.pt.md §7: the same steps (see
# inside.ps1) in two new Windows Sandboxes, one with Scoop doing them and one
# with rscoop-cli, then the snapshots of each step compared.
#
# Nothing on this PC is changed but the work folder (target\sandbox): the
# sandboxes download Scoop, git, the buckets and the apps from the Internet,
# and keep the downloads in target\sandbox\share\cache for the next run.
#
# The scenarios (-Scenario, several or 'all'):
#   default   user apps, the default settings, an app@version, and broken
#             apps repaired (step 9-repaired: rscoop-cli's repair against
#             Scoop's install and update)
#   global    the apps installed with --global (C:\ProgramData\scoop, the
#             variables of the machine, the Start menu of all users)
#   settings  no_junction and use_isolated_path on
#   heavy     apps with installers and scripts of their own
#   sqlite    use_sqlite_cache on, the buckets 30 commits behind: `update`,
#             then the apps (scoop.db compared row by row)
#   bench     the default one, then the other commands that write (step
#             8-extras); the times of both sides in the report
#   benchtuned the bench one with aria2, 7zip and lessmsi, and the performance
#             settings of docs/rscoop.pt.md §21
#   benchscoop the bench one with rscoop_use_scoop handing install, update,
#             uninstall, import and reset to Scoop (what handing over costs)
#   tweaks    times only: download, install, reads (three times each),
#             app@version and uninstall with each set of settings (no
#             aria2, aria2, everything of docs/rscoop.pt.md §21), each with
#             a new, empty cache
#
# Usage:
#   ./apps/rscoop-cli/sandbox/sandbox.ps1                       the default scenario, both sides, then the comparison
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -Scenario all         every scenario
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -Scenario global -Side rscoop   one side again (the other's results stay)
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -Scenario bench -Side all   also rscoop with colours (its times only)
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -Scenario bench -Side rscoop-hook   through the function of 'rscoop-cli hook'
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -CompareOnly          only the comparison (of the scenarios asked)
#   ./apps/rscoop-cli/sandbox/sandbox.ps1 -Prepare              the shared folder and the .wsb files, nothing started
#   ... -KeepOpen                                               the sandbox stays open (one side only)
#   ... -OnRunner -Side official|rscoop                             the steps on this machine, with no sandbox: only on a
#                                                               GitHub runner (scoop-compat.yml), as it installs Scoop in C:\scoop
param(
    [ValidateSet('default', 'global', 'settings', 'heavy', 'sqlite', 'bench', 'benchtuned', 'benchscoop', 'tweaks', 'all')][string[]]$Scenario = @('default'),
    [ValidateSet('both', 'all', 'official', 'rscoop', 'rscoop-color', 'rscoop-hook')][string]$Side = 'both',
    [string]$Exe = 'target\release-small\rscoop-cli.exe',
    [string]$Work = 'target\sandbox',
    [int]$Minutes = 90,
    [switch]$CompareOnly,
    [switch]$Prepare,
    [switch]$KeepOpen,
    [switch]$OnRunner
)
$ErrorActionPreference = 'Stop'
# -Exe and -Work count from the root of the repository, wherever this runs from.
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\..'))
$Work = [IO.Path]::GetFullPath([IO.Path]::Combine($repository, $Work))
$Exe = [IO.Path]::GetFullPath([IO.Path]::Combine($repository, $Exe))
$share = Join-Path $Work 'share'
$here = $PSScriptRoot

# apps: installed in step 1; updated: again (--force) in step 2; first:
# removed in step 4 (the last one with --purge), the others by Scoop in
# step 5; version: installed in step 7 (an app the import does not bring).
$plans = [ordered]@{
    default  = [ordered]@{
        apps    = @('jq', 'which', 'psutils', 'gsudo', 'oh-my-posh', 'extras/notepadplusplus', 'extras/everything', 'extras/posh-git', 'extras/ditto')
        updated = @('jq', 'gsudo', 'notepadplusplus', 'everything')
        first   = @('notepadplusplus', 'everything', 'posh-git', 'ditto')
        version = 'fzf@0.74.3'
        repair  = $true
    }
    global   = [ordered]@{
        apps    = @('jq', 'psutils', 'gsudo', 'extras/notepadplusplus', 'extras/posh-git')
        updated = @('jq', 'notepadplusplus')
        first   = @('notepadplusplus', 'posh-git')
        global  = $true
    }
    settings = [ordered]@{
        apps     = @('jq', 'gsudo', 'oh-my-posh', 'extras/notepadplusplus', 'extras/ditto')
        updated  = @('jq', 'notepadplusplus')
        first    = @('notepadplusplus', 'ditto')
        settings = [ordered]@{ no_junction = 'true'; use_isolated_path = 'true' }
    }
    heavy    = [ordered]@{
        apps    = @('python', 'extras/vscode', 'extras/windows-terminal')
        updated = @('python')
        first   = @('vscode', 'windows-terminal')
    }
    sqlite   = [ordered]@{
        apps     = @('jq', 'gsudo', 'extras/notepadplusplus')
        updated  = @('jq', 'notepadplusplus')
        first    = @('notepadplusplus')
        version  = 'fzf@0.74.3'
        settings = [ordered]@{ use_sqlite_cache = 'true' }
        sync     = 30
    }
    bench    = [ordered]@{
        apps    = @('jq', 'which', 'psutils', 'gsudo', 'oh-my-posh', 'extras/notepadplusplus', 'extras/everything', 'extras/posh-git', 'extras/ditto')
        updated = @('jq', 'gsudo', 'notepadplusplus', 'everything')
        first   = @('notepadplusplus', 'everything', 'posh-git', 'ditto')
        version = 'fzf@0.74.3'
        extras  = $true
    }
    benchtuned = [ordered]@{
        apps     = @('jq', 'which', 'psutils', 'gsudo', 'oh-my-posh', 'extras/notepadplusplus', 'extras/everything', 'extras/posh-git', 'extras/ditto')
        updated  = @('jq', 'gsudo', 'notepadplusplus', 'everything')
        first    = @('notepadplusplus', 'everything', 'posh-git', 'ditto')
        version  = 'fzf@0.74.3'
        extras   = $true
        helpers  = @('aria2', '7zip', 'lessmsi')
        settings = [ordered]@{
            'aria2-enabled' = 'true'; 'aria2-max-connection-per-server' = '16'; 'aria2-split' = '16'; 'aria2-min-split-size' = '2M'
            'aria2-warning-enabled' = 'false'; use_sqlite_cache = 'true'; use_external_7zip = 'true'; use_lessmsi = 'true'
            use_git_history = 'false'
        }
    }
    benchscoop = [ordered]@{
        apps     = @('jq', 'which', 'psutils', 'gsudo', 'oh-my-posh', 'extras/notepadplusplus', 'extras/everything', 'extras/posh-git', 'extras/ditto')
        updated  = @('jq', 'gsudo', 'notepadplusplus', 'everything')
        first    = @('notepadplusplus', 'everything', 'posh-git', 'ditto')
        version  = 'fzf@0.74.3'
        extras   = $true
        settings = [ordered]@{ rscoop_use_scoop = 'install,update,uninstall,import,reset' }
    }
    tweaks   = [ordered]@{
        apps    = @('nodejs', 'cmake', 'meson', 'gh', 'extras/vscode')
        reads   = @('list', 'search python', 'info nodejs', 'status --local', 'export', 'shim list')
        version = 'fzf@0.74.3'
        tweaks  = [ordered]@{
            plain = [ordered]@{ 'aria2-enabled' = 'false' }
            aria2 = [ordered]@{ 'aria2-enabled' = 'true'; 'aria2-warning-enabled' = 'false' }
            tuned = [ordered]@{
                'aria2-enabled' = 'true'; 'aria2-max-connection-per-server' = '16'; 'aria2-split' = '16'; 'aria2-min-split-size' = '2M'
                'aria2-warning-enabled' = 'false'; use_sqlite_cache = 'true'; use_external_7zip = 'true'; use_lessmsi = 'true'
                use_git_history = 'false'
            }
        }
    }
}
# `all` is the comparisons; bench is the default one with the other commands, for their times.
$scenarios = if ($Scenario -contains 'all') { @($plans.Keys | Where-Object { $_ -notin 'bench', 'benchtuned', 'benchscoop', 'tweaks' }) } else { $Scenario }

function Start-Side([string]$scenario, [string]$name) {
    $results = Join-Path $share "results\$scenario"
    $plan = $plans[$scenario]
    $plan['scenario'] = $scenario
    $plan | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $share 'plan.json')
    if ($OnRunner) {
        # A new runner for each side: the steps run on it, by Windows PowerShell as in the sandbox.
        $out = Join-Path $results $name
        # As in the sandbox, no PowerShell 7: rscoop-cli would run the
        # scripts of manifests there, and Scoop in Windows PowerShell.
        $env:PATH = ($env:PATH -split ';' | Where-Object { $_ -and $_ -notmatch '\\PowerShell\\7' }) -join ';'
        powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $share 'inside.ps1') -Side $name -Share $share
        if (Test-Path "$out\failed.txt") { throw "The steps failed for '$name': $(Get-Content -Raw "$out\failed.txt")" }
        if (-not (Test-Path "$out\done.txt")) { throw "The steps for '$name' did not end: see $out\transcript.txt" }
        return
    }
    $wsb = Join-Path $Work "$name.wsb"
    $command = "powershell.exe -ExecutionPolicy Bypass -Command `"Start-Process powershell.exe -ArgumentList '-NoExit','-NoProfile','-ExecutionPolicy','Bypass','-File','C:\share\inside.ps1','-Side','$name'`""
    @"
<Configuration>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$share</HostFolder>
      <SandboxFolder>C:\share</SandboxFolder>
      <ReadOnly>false</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <MemoryInMB>4096</MemoryInMB>
  <LogonCommand>
    <Command>$([Security.SecurityElement]::Escape($command))</Command>
  </LogonCommand>
</Configuration>
"@ | Set-Content -LiteralPath $wsb -Encoding UTF8
    if ($Prepare) { Write-Host "Ready: $wsb"; return }
    $out = Join-Path $results $name
    if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
    Write-Host "Starting the sandbox for '$scenario', '$name' ($wsb)..." -ForegroundColor Cyan
    Start-Process -FilePath "$env:SystemRoot\System32\WindowsSandbox.exe" -ArgumentList "`"$wsb`""
    if ($KeepOpen) { return }
    $deadline = (Get-Date).AddMinutes($Minutes)
    while (-not (Test-Path "$out\done.txt") -and -not (Test-Path "$out\failed.txt")) {
        if ((Get-Date) -gt $deadline) { throw "The sandbox for '$name' did not finish in $Minutes minutes: see $out\transcript.txt" }
        Start-Sleep -Seconds 20
    }
    # A sandbox where something failed stays open, to be looked at.
    if (Test-Path "$out\failed.txt") { throw "The steps failed in the sandbox for '$name' (it is still open): $(Get-Content -Raw "$out\failed.txt")" }
    # Only one sandbox at a time: this one is closed from here (shut down
    # from inside, Windows 10 says the connection was lost).
    Get-Process -Name 'WindowsSandboxClient', 'WindowsSandbox' -ErrorAction SilentlyContinue | Stop-Process -Force
    $deadline = (Get-Date).AddMinutes(5)
    while (Get-Process -Name 'WindowsSandbox', 'WindowsSandboxClient' -ErrorAction SilentlyContinue) {
        if ((Get-Date) -gt $deadline) { throw 'The sandbox did not close: close it and run again with -Side or -CompareOnly.' }
        Start-Sleep -Seconds 5
    }
    Start-Sleep -Seconds 10
}

# The lines added (+) and removed (-) from `before` to `after`.
function Get-Change($before, $after) {
    $seen = New-Object 'System.Collections.Generic.HashSet[string]'
    foreach ($line in $before) { [void]$seen.Add([string]$line) }
    $now = New-Object 'System.Collections.Generic.HashSet[string]'
    foreach ($line in $after) { [void]$now.Add([string]$line); if (-not $seen.Contains([string]$line)) { "+$line" } }
    foreach ($line in $before) { if (-not $now.Contains([string]$line)) { "-$line" } }
}

function Compare-Steps([string]$scenario, $report) {
    $results = Join-Path $share "results\$scenario"
    $differences = 0
    $steps = @(Get-ChildItem -LiteralPath "$results\official" -Filter '*.json' -ErrorAction SilentlyContinue | Where-Object Name -match '^\d-' | ForEach-Object BaseName | Sort-Object)
    if (-not $steps -and -not $plans[$scenario].tweaks) { $report.Add("missing    $scenario"); return 1 }
    $report.Add("== $scenario")
    foreach ($step in $steps) {
        $a = "$results\official\$step.json"
        $b = "$results\rscoop\$step.json"
        if (-not (Test-Path $a) -or -not (Test-Path $b)) {
            $report.Add("missing    $step"); $differences++; continue
        }
        $official = Get-Content -LiteralPath $a -Raw | ConvertFrom-Json
        $ours = Get-Content -LiteralPath $b -Raw | ConvertFrom-Json
        # With the snapshots taken before the steps: what each side changed
        # from its own (runners differ; sandboxes start alike, so the same).
        $bases = foreach ($s in 'official', 'rscoop') {
            $file = "$results\$s\base.json"
            if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Raw | ConvertFrom-Json }
        }
        $bases = @($bases)
        foreach ($section in 'tree', 'env', 'registry', 'shortcuts', 'globaltree', 'machineenv', 'globalshortcuts', 'config', 'db') {
            $left = @($official.$section)
            $right = @($ours.$section)
            if ($bases.Count -eq 2) {
                $left = @(Get-Change @($bases[0].$section) $left)
                $right = @(Get-Change @($bases[1].$section) $right)
            }
            $diff = @(Compare-Object $left $right)
            if ($diff.Count -eq 0) {
                $report.Add("same       $step $section ($($left.Count))")
            } else {
                $differences++
                $report.Add("different  $step $section ($($diff.Count) lines)")
                foreach ($d in $diff | Select-Object -First 40) {
                    $who = if ($d.SideIndicator -eq '<=') { 'Scoop    ' } else { 'rscoop   ' }
                    $report.Add("    $who $($d.InputObject)")
                }
            }
        }
    }
    foreach ($s in 'official', 'rscoop') {
        if (Test-Path "$results\$s\codes.txt") { $report.Add("exit codes, ${s}: $((Get-Content "$results\$s\codes.txt") -join '; ')") }
    }
    # The time of each step, side by side (ms).
    $times = @{}
    foreach ($s in 'official', 'rscoop', 'rscoop-color') {
        $file = "$results\$s\times.txt"
        if (Test-Path $file) { $times[$s] = @(Get-Content $file | ForEach-Object { , ($_ -split "`t") }) }
    }
    # Scoop, rscoop and (when it ran) rscoop with colours.
    if ($times.official -and $times.rscoop) {
        for ($i = 0; $i -lt [math]::Min($times.official.Count, $times.rscoop.Count); $i++) {
            $colour = if ($times['rscoop-color'] -and $i -lt $times['rscoop-color'].Count) { '{0,8} ms' -f $times['rscoop-color'][$i][1] } else { '' }
            $report.Add(('time       {0,-60} {1,8} ms {2,8} ms {3}' -f $times.official[$i][0], $times.official[$i][1], $times.rscoop[$i][1], $colour))
        }
    }
    return $differences
}

function Compare-All {
    $report = New-Object System.Collections.Generic.List[string]
    $differences = 0
    foreach ($s in $scenarios) { $differences += Compare-Steps $s $report }
    $report | Set-Content -LiteralPath (Join-Path $Work 'report.txt') -Encoding UTF8
    foreach ($line in $report) {
        $color = if ($line -like 'same*') { 'Green' } elseif ($line -like 'different*' -or $line -like 'missing*') { 'Red' } else { 'Gray' }
        Write-Host $line -ForegroundColor $color
    }
    Write-Host "Report: $(Join-Path $Work 'report.txt')"
    return $differences
}

if (-not $CompareOnly) {
    if ($OnRunner) {
        # It installs Scoop in C:\scoop and changes the user's variables: never on a PC of someone's.
        if ($env:GITHUB_ACTIONS -ne 'true') { throw '-OnRunner runs only on a GitHub runner (it installs Scoop in C:\scoop).' }
        if ($Side -notin 'official', 'rscoop') { throw '-OnRunner runs one side: -Side official or -Side rscoop.' }
    } elseif (-not (Test-Path "$env:SystemRoot\System32\WindowsSandbox.exe")) { throw 'Windows Sandbox is not enabled on this PC.' }
    if ($KeepOpen -and $Side -in 'both', 'all') { throw '-KeepOpen runs one side: add -Side official or -Side rscoop.' }
    New-Item -ItemType Directory -Force -Path $share, (Join-Path $share 'cache') | Out-Null
    # On a runner the build is downloaded into the shared folder already.
    $copy = Join-Path $share 'rscoop-cli.exe'
    if ($Exe -ne $copy) { Copy-Item -LiteralPath $Exe -Destination $copy -Force }
    Copy-Item -LiteralPath (Join-Path $here 'inside.ps1'), (Join-Path $here 'snapshot.ps1') -Destination $share -Force
    $sides = switch ($Side) { 'both' { 'official', 'rscoop' } 'all' { 'official', 'rscoop', 'rscoop-color' } default { @($Side) } }
    # New versions for a new comparison; one side again keeps the other's.
    if ($Side -in 'both', 'all' -and -not $Prepare -and (Test-Path "$share\pins.json")) { Remove-Item -LiteralPath "$share\pins.json" }
    foreach ($sc in $scenarios) {
        foreach ($s in $sides) { Start-Side $sc $s }
    }
    if ($KeepOpen -or $Prepare -or $OnRunner) { return }
}
exit (Compare-All)
