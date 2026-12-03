# Runs in Windows Sandbox (Windows PowerShell 5.1), started by sandbox.ps1.
# The same steps on a new Windows each time, with Scoop in C:\scoop; only who
# does the steps marked * changes (Scoop's installer, git and the buckets are
# always Scoop's):
#
#   0-synced       * `update` of the buckets, when the plan has them some
#                    commits behind (`sync`)
#   1-installed    * `install` of the apps (with --global in that scenario)
#   2-updated      * `update --force` of the updated apps (the same version
#                    again: the whole path of an update, the old folder kept)
#   3-reset        * the same damage (current junctions, shims, shortcuts,
#                    the variables and PATH entries of the apps gone), then
#                    `reset *`
#   4-uninstalled  * `uninstall` of the first apps, the last one with --purge
#   5-official       `uninstall` of the others by Scoop (what the other one
#                    left must be removable by Scoop)
#   6-imported     * `import` of the `scoop export` made after step 1
#   7-version      * `install <app>@<version>` (only when the plan has one)
#   8-extras       * hold, unhold, config, alias, shim, download, cache rm,
#                    cleanup, bucket add|rm, update (only with `extras`)
#   9-repaired     * apps broken, then `repair` (Scoop: `install` and
#                    `update`; only with `repair`)
#
# The time of each step marked * goes to times.txt.
#
# The scenario (plan.json, written by sandbox.ps1) gives the apps, whether
# they are global, and settings put before them with `scoop config`.
#
# -Side official: by Scoop; -Side rscoop: by rscoop-cli, with
# RSCOOP_NATIVE=1. A snapshot (snapshot.ps1) after each step goes to
# C:\share\results\<scenario>\<side>, then done.txt (or failed.txt). The
# first side writes the commits of the buckets to pins.json and the others
# use them, so both install the same versions. The downloads are kept in
# C:\share\cache for the next run.
param(
    [Parameter(Mandatory)][ValidateSet('official', 'rscoop', 'rscoop-color', 'rscoop-hook')][string]$Side,
    [string]$Share = 'C:\share'
)
$ErrorActionPreference = 'Continue'
$plan = Get-Content -LiteralPath "$Share\plan.json" -Raw | ConvertFrom-Json
$results = "$Share\results\$($plan.scenario)\$Side"
New-Item -ItemType Directory -Force -Path $results | Out-Null
Start-Transcript -LiteralPath "$results\transcript.txt" | Out-Null
$root = 'C:\scoop'
$globalRoot = "$env:ProgramData\scoop"
$env:SCOOP_CACHE = "$Share\cache"
# A list even with one word (an if gives back the word alone).
$scope = @(if ($plan.global) { '--global' })

function Save-Step([string]$name) {
    & "$Share\snapshot.ps1" -Root $root -GlobalRoot $globalRoot -Out "$results\$name.json"
}

function Invoke-Tool {
    # One list of words: `scoop @args` would pass a list inside the list as
    # one argument (and the program, unfolded, would not).
    $words = @($args | ForEach-Object { $_ })
    $line = $words -join ' '
    Write-Host "> $Side $line" -ForegroundColor Cyan
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if ($Side -eq 'official') {
        scoop @words
    } elseif ($Side -eq 'rscoop-hook') {
        # The function of `rscoop-cli hook`, by another name (this script's
        # own `scoop` calls stay Scoop's), with the root of the session.
        if (-not (Get-Command Invoke-HookScoop -ErrorAction Ignore)) {
            $text = (& "$Share\rscoop-cli.exe" hook | Out-String) -replace 'function scoop \{', 'function global:Invoke-HookScoop {' -replace 'function sco \{ scoop @args \}', ''
            Invoke-Expression $text
        }
        $env:RSCOOP_NATIVE = '1'
        Invoke-HookScoop @words
        Remove-Item Env:\RSCOOP_NATIVE
    } else {
        $env:RSCOOP_NATIVE = '1'
        # rscoop-color: the colours forced on (not a terminal: the transcript).
        if ($Side -eq 'rscoop-color') { $env:FORCE_COLOR = '1' }
        & "$Share\rscoop-cli.exe" --root $root @words
        Remove-Item Env:\RSCOOP_NATIVE, Env:\FORCE_COLOR -ErrorAction SilentlyContinue
    }
    $code = $LASTEXITCODE
    $clock.Stop()
    "$Side $line -> $code" | Add-Content -LiteralPath "$results\codes.txt"
    "$script:Label$line`t$([int]$clock.Elapsed.TotalMilliseconds)" | Add-Content -LiteralPath "$results\times.txt"
}

# The same damage in one scope: current junctions, shims, shortcuts, the
# variables of env_set and the PATH entries of the apps.
function Remove-Links([string]$base, [string]$target, [string]$menuFolder) {
    if (-not (Test-Path -LiteralPath "$base\apps")) { return }
    foreach ($app in Get-ChildItem -LiteralPath "$base\apps" -Directory | Where-Object Name -ne 'scoop') {
        $current = Join-Path $app.FullName 'current'
        if (Test-Path -LiteralPath $current) {
            attrib -R /L $current
            [IO.Directory]::Delete($current)
        }
        $file = Get-ChildItem -LiteralPath $app.FullName -Directory | ForEach-Object {
            Join-Path $_.FullName 'scoop-manifest.json'
            Join-Path $_.FullName 'manifest.json'
        } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        $manifest = if ($file) { Get-Content -LiteralPath $file -Raw | ConvertFrom-Json } else { $null }
        $set = if ($manifest.architecture.'64bit'.env_set) { $manifest.architecture.'64bit'.env_set } else { $manifest.env_set }
        if ($set) {
            foreach ($name in @($set.PSObject.Properties | ForEach-Object Name | Where-Object { $_ })) {
                [Environment]::SetEnvironmentVariable($name, $null, $target)
            }
        }
    }
    if (Test-Path -LiteralPath "$base\shims") {
        Get-ChildItem -LiteralPath "$base\shims" -Force | Where-Object Name -notlike 'scoop*' | Remove-Item -Force
    }
    $menu = Join-Path ([Environment]::GetFolderPath($menuFolder)) 'Programs\Scoop Apps'
    if (Test-Path -LiteralPath $menu) { Get-ChildItem -LiteralPath $menu -Force | Remove-Item -Recurse -Force }
    foreach ($variable in 'PATH', 'SCOOP_PATH') {
        $value = [Environment]::GetEnvironmentVariable($variable, $target)
        if ($value) {
            $kept = $value -split ';' | Where-Object { $_ -and $_ -notlike "$base\apps\*" }
            [Environment]::SetEnvironmentVariable($variable, ($kept -join ';'), $target)
        }
    }
}

try {
    # 1. Scoop as its installer leaves it, then the apps.
    Set-ExecutionPolicy -Scope CurrentUser -ExecutionPolicy Bypass -Force
    $installer = "$env:TEMP\install-scoop.ps1"
    Invoke-RestMethod -Uri 'https://get.scoop.sh' -OutFile $installer
    & $installer -RunAsAdmin -ScoopDir $root
    $env:PATH = "$root\shims;$env:PATH"
    scoop install git
    # The installer brings `main` as a zip (there is no git yet): a clone
    # instead, as `scoop update` would make it, so that it can be pinned.
    scoop bucket rm main
    scoop bucket add main
    scoop bucket add extras
    $pins = "$Share\pins.json"
    if (Test-Path -LiteralPath $pins) {
        $pinned = Get-Content -LiteralPath $pins -Raw | ConvertFrom-Json
        foreach ($p in $pinned.PSObject.Properties) {
            git -C "$root\buckets\$($p.Name)" fetch -q origin
            git -C "$root\buckets\$($p.Name)" reset -q --hard $p.Value
        }
    } else {
        $commits = [ordered]@{}
        foreach ($b in 'main', 'extras') { $commits[$b] = [string](git -C "$root\buckets\$b" rev-parse HEAD) }
        $commits | ConvertTo-Json | Set-Content -LiteralPath $pins
    }
    if ($plan.sync) {
        # The buckets some commits behind the pin, with a local branch at the
        # pin as what they pull: `update` brings the same commits on both sides.
        foreach ($b in 'main', 'extras') {
            $dir = "$root\buckets\$b"
            $pin = [string](git -C $dir rev-parse HEAD)
            $branch = [string](git -C $dir branch --show-current)
            git -C $dir branch -f pinned $pin
            git -C $dir reset -q --hard "$pin~$($plan.sync)"
            git -C $dir config "branch.$branch.remote" .
            git -C $dir config "branch.$branch.merge" refs/heads/pinned
        }
    }
    # Helpers some settings need (aria2, 7zip, lessmsi), by Scoop.
    if ($plan.helpers) { scoop install @($plan.helpers) }
    foreach ($s in @($plan.settings.PSObject.Properties)) {
        scoop config $s.Name $s.Value
    }
    if ($Side -eq 'rscoop-color') { scoop config rscoop_color_output true }
    # Before any step: on GitHub runners, which are not all alike, only what
    # each side changed from here is compared.
    Save-Step 'base'
    if ($plan.sync) {
        # 0. The buckets brought up to the pin (with the SQLite cache, the
        #    manifests that changed go into scoop.db). Scoop itself held: as
        #    the installer leaves it (no git), Scoop would replace its own
        #    folder, which it cannot while it runs.
        scoop config hold_update_until '2999-01-01'
        Invoke-Tool update
        scoop config rm hold_update_until
        Save-Step '0-synced'
    }
    if ($plan.tweaks) {
        # The times only (no snapshots): each set of settings with a new,
        # empty cache, so that the downloads come from the Internet.
        scoop install aria2 7zip lessmsi
        $names = @($plan.apps | ForEach-Object { ($_ -split '/')[-1] })
        foreach ($set in $plan.tweaks.PSObject.Properties) {
            foreach ($s in @($set.Value.PSObject.Properties)) { scoop config $s.Name $s.Value }
            $env:SCOOP_CACHE = "C:\cache-$($set.Name)"
            $script:Label = "[$($set.Name)] "
            Invoke-Tool download @($plan.apps)
            Invoke-Tool install @($plan.apps)
            foreach ($read in @($plan.reads)) {
                foreach ($i in 1..3) { Invoke-Tool @($read -split ' ') }
            }
            if ($plan.version) { Invoke-Tool install $plan.version }
            Invoke-Tool uninstall @($names) @(if ($plan.version) { ($plan.version -split '@')[0] })
            foreach ($s in @($set.Value.PSObject.Properties)) { scoop config rm $s.Name }
        }
        $script:Label = ''
        'done' | Set-Content -LiteralPath "$results\done.txt"
        return
    }
    Invoke-Tool install @($plan.apps) @scope
    scoop list 6>$null | Select-Object Name, Version | Format-Table | Out-String | Set-Content -LiteralPath "$results\versions.txt"
    Save-Step '1-installed'
    scoop export 6>$null | Set-Content -LiteralPath "$results\scoopfile.json"

    # 2. The same version again, by the whole path of an update.
    Invoke-Tool update @($plan.updated) --force @scope
    Save-Step '2-updated'

    # 3. The same damage on both sides, then reset.
    Remove-Links $root 'User' 'StartMenu'
    Remove-Links $globalRoot 'Machine' 'CommonStartMenu'
    Invoke-Tool reset '*'
    Save-Step '3-reset'

    # 4. Uninstall the first apps, the last of them with its persisted data.
    $first = @($plan.first)
    if ($first.Count -gt 1) { Invoke-Tool uninstall @($first[0..($first.Count - 2)]) @scope }
    Invoke-Tool uninstall $first[-1] --purge @scope
    Save-Step '4-uninstalled'

    # 5. Scoop removes the rest, global apps first.
    if (Test-Path -LiteralPath "$globalRoot\apps") {
        $rest = @(Get-ChildItem -LiteralPath "$globalRoot\apps" -Directory | ForEach-Object Name)
        if ($rest) { scoop uninstall @rest --global }
    }
    $rest = @(Get-ChildItem -LiteralPath "$root\apps" -Directory | Where-Object Name -ne 'scoop' | ForEach-Object Name)
    if ($rest) { scoop uninstall @rest }
    Save-Step '5-official'

    # 6. Everything back from the export of step 1.
    Invoke-Tool import "$results\scoopfile.json"
    Save-Step '6-imported'

    # 7. A version that is not the bucket's (app@version), with git there
    #    again to look for it in the history.
    if ($plan.version) {
        Invoke-Tool install $plan.version
        Save-Step '7-version'
    }

    # 9. Broken apps repaired (only when the plan has `repair`): jq failed
    #    with no data left (its `current` and scoop-install.json gone), gsudo
    #    without its `current`, and the app@version of step 7 outdated. Scoop
    #    by what `repair` stands for: `install` (which resets or removes a
    #    failed installation first) and `update`.
    if ($plan.repair) {
        foreach ($app in 'jq', 'gsudo') {
            $current = "$root\apps\$app\current"
            attrib -R /L $current
            [IO.Directory]::Delete($current)
        }
        Get-ChildItem -LiteralPath "$root\apps\jq" -Directory | ForEach-Object {
            foreach ($name in 'install.json', 'scoop-install.json') { Remove-Item -LiteralPath "$($_.FullName)\$name" -ErrorAction Ignore }
        }
        # The version before the bucket's, from its history, put in by Scoop.
        $updated = ($plan.version -split '@')[0]
        $bucket = "$root\buckets\main"
        $commits = @(git -C $bucket log --format=%H -n 10 -- "bucket/$updated.json")
        $latest = (git -C $bucket show "$($commits[0]):bucket/$updated.json" | Out-String | ConvertFrom-Json).version
        $older = $commits | ForEach-Object { (git -C $bucket show "${_}:bucket/$updated.json" | Out-String | ConvertFrom-Json).version } |
            Where-Object { $_ -ne $latest } | Select-Object -First 1
        scoop uninstall $updated
        scoop install "$updated@$older"
        # An app@version is recorded with its generated manifest, never behind:
        # recorded with the bucket instead, as an app left behind by it.
        $info = "$root\apps\$updated\$older\scoop-install.json"
        if (-not (Test-Path -LiteralPath $info)) { $info = "$root\apps\$updated\$older\install.json" }
        $data = Get-Content -LiteralPath $info -Raw | ConvertFrom-Json
        [ordered]@{ architecture = $data.architecture; bucket = 'main' } | ConvertTo-Json | Set-Content -LiteralPath $info
        if ($Side -eq 'official') {
            Invoke-Tool install jq gsudo
            Invoke-Tool update $updated
        } else {
            Invoke-Tool repair --keep
        }
        Save-Step '9-repaired'
    }

    # 8. The other commands that write (only when the plan has `extras`).
    if ($plan.extras) {
        Invoke-Tool hold jq
        Invoke-Tool unhold jq
        Invoke-Tool config rscoop_bench yes
        Invoke-Tool config rm rscoop_bench
        Invoke-Tool alias add bench 'scoop list' 'A bench alias'
        Invoke-Tool alias rm bench
        Invoke-Tool shim add benchjq "$root\apps\jq\current\jq.exe"
        Invoke-Tool shim rm benchjq
        Invoke-Tool download jq
        Invoke-Tool cache rm jq
        Invoke-Tool cleanup '*'
        Invoke-Tool bucket add versions
        Invoke-Tool bucket rm versions
        # The buckets only: Scoop as the installer leaves it (no git) held.
        scoop config hold_update_until '2999-01-01'
        Invoke-Tool update
        scoop config rm hold_update_until
        Save-Step '8-extras'
    }
    'done' | Set-Content -LiteralPath "$results\done.txt"
} catch {
    $_ | Out-String | Set-Content -LiteralPath "$results\failed.txt"
    Write-Host $_ -ForegroundColor Red
} finally {
    Stop-Transcript | Out-Null
}
# The host closes the sandbox when it sees done.txt (shutting it down from
# here makes Windows 10 say the connection was lost).
