# rscoop-cli

*Read this in [Portuguese](README.pt.md).*

[Scoop](https://scoop.sh), faster. It works on the same installation as Scoop: rscoop-cli does itself
every command of Scoop but `create`, `virustotal` and `shim alter`, which it hands to Scoop, so it can be
used in place of `scoop`. **Which commands Scoop does is your choice**: the setting
`rscoop_use_scoop` (`sco config rscoop_use_scoop install,uninstall`) lists the ones to hand to Scoop, and
`RSCOOP_NATIVE=0` hands it every command that installs or removes apps. The plan for the rest is in
[docs/rscoop.pt.md](../../docs/rscoop.pt.md).

It also **validates the installation** (`checkup full`), which is what it did before it had commands. One 3.5 MB
executable; texts in English, Portuguese and Spanish.

## Commands

```bat
rscoop-cli list
rscoop-cli search ripgrep
rscoop-cli update
rscoop-cli status
rscoop-cli install ripgrep
```

`sco`, `sco -h` and `sco help` show the list of `scoop help` (the commands of the installation's Scoop and its
aliases, with their summaries) with a column that says who runs each one with your settings (`sco`, `Scoop`, or
`sco` but for a part, such as `shim alter`); then the commands only rscoop-cli has, the settings that change how
apps are fetched and unpacked (aria2, 7-Zip, the SQLite cache, lessmsi) and those of rscoop-cli (what is handed to
Scoop, `rscoop_stop_on_error`, colours, `RSCOOP_NATIVE`). `sco help <command>` shows the help of one command.

| Command | What it does |
|---|---|
| `list [query]`, `search [query]` | The installed apps; the apps of the local buckets (by name and by program). |
| `info <app> [-v]`, `cat <app>`, `home <app>` | What is known about an app, its manifest, its web page. |
| `status [--local]` | Whether Scoop and the buckets are behind (asked at the same time), then the outdated, broken, deprecated and removed apps. `--local` skips the network. |
| `which`, `prefix`, `depends` | The program behind a command, the folder of an app, what an app needs. |
| `export [-c]`, `checkup [full [options]]` | The installation as JSON; `checkup` writes what `scoop checkup` writes, and `checkup full` then also runs the checks below (their options apply). |
| `update` | Without app names: pulls Scoop and the buckets, the buckets at the same time. |
| `bucket list\|known\|add\|add-fast\|rm`, `config [name [value]]`, `alias add\|rm\|list` | Buckets, settings and aliases. `bucket add-fast <name> [repo]` (rscoop-cli's own) clones only the last commit: `extras` in 8.5 s instead of 33 s, `versions` in 4.3 s instead of 21 s; the history comes the first time an `app@version` of that bucket needs it, and the bucket is then a clone like Scoop's. Until then Scoop's own `app@version` does not find older versions there (it falls back to `autoupdate`). |
| `download <app…> [-f] [-s] [-a arch]` | The files of apps into the cache, with their hashes checked (aria2 when Scoop would use it). |
| `cache show\|rm`, `cleanup <app…>\|* [-g] [-k]` | What is kept: downloads and old versions. |
| `hold`, `unhold` | Keep apps (or `scoop` itself) at their version. |
| `shim add\|rm\|list\|info [-g]` | Shims as Scoop makes them (`.exe` and `.shim`, `.cmd`, `.ps1`, `sh`); one of another app is kept aside and comes back. `shim alter` is Scoop's. |
| `install <app…> [-giksu]`, `update <app…>\|* [-gfiksqr]`, `import <scoopfile.json>`, `reset <app…>\|*`, `uninstall <app…> [-g] [-p]` | Install, update, import, reset and remove apps; compared with Scoop in Windows Sandbox (user and global apps, `no_junction`, `use_isolated_path`, installers). The extraction and the scripts of manifests run in Scoop's own code; `app@version` comes from the bucket's git history; manifests from a file or an address stay Scoop's. |
| `outdated`, `leaves`, `uses <app>`, `size [app…]`, `bucket unused` | Not in Scoop: the apps behind their bucket, those nothing needs, those that need an app, what each takes, buckets nothing came from. |
| `repair [app…] [-y\|-k] [-n]` | Not in Scoop: fixes what `status` shows (see below). |
| `schedule add\|show\|rm\|run` | Not in Scoop: scheduled maintenance (see below). |

**Where it is more careful than Scoop:** `bucket rm` only takes the name of a bucket (`bucket rm ..`
would remove the installation); `cleanup` removes nothing when the current version cannot be told, and
never goes through a link into `persist`. **What it leaves to Scoop:** an update that would reset
Scoop's own repository (another repository or branch, no git), turning the SQLite cache on, manifests
from a file or a web address, and downloads through a proxy, FTP or FossHub. The help of each command
(`sco install -h`, `sco help install`) is Scoop's, read by rscoop-cli from the command's script as Scoop reads it.

**When an app fails:** in an `install`, `update`, `uninstall` or `import` of several apps, Scoop stops at the first
that fails (a wrong hash, for example) and the next ones are not done; in an `update *` the failed one is then the
first, and the command fails again at once. rscoop-cli goes on with the others, skips those that need the one that
failed and says at the end which were not done (exit code 1). `sco config rscoop_stop_on_error true` brings back
Scoop's behaviour.

**Repairing what `status` shows:** `sco repair` first updates the buckets (a wrong hash is usually fixed there), shows
what it will do (`-n` stops there) and then, for each app (or only those named):

| `status` shows | `repair` does |
|---|---|
| `Install failed` with a version still there | `reset` (what Scoop's `install` does first); if that is not enough, as below. |
| `Install failed` (also with `Manifest removed`: no installation data left) | `uninstall` (persisted data kept) and `install` from the bucket it came from (else the bucket that has it now), up to 3 times. If it still fails: when the app is gone, it says so and how to install it later; when its folder is left broken, it asks whether to remove it (`-y` removes it, `-k` keeps it; with no console to ask, it is kept). |
| `Missing Dependencies` | `install` of them. |
| A newer version (not held) | `update`, once; an update that leaves the app broken goes through the repair above. When the app is running (a file in use), it says to close it and run `repair` again. |
| `Held package`, `Deprecated`, `Manifest removed` alone | Nothing: they are listed at the end. |

Each step is the command of rscoop-cli (or Scoop's, for the commands you hand to Scoop), so it shows what it would show
alone. At the end: what was repaired, removed, no longer installed, not updated and still broken (exit code 1 if
something is left). Global apps need an administrator. `--fix` (below) is another thing: paths to an old root.

**Updating apps that are running:** Scoop does not update an app while a program of its is running (its files are in
use), and neither does rscoop-cli. With `-r`/`--restart` (rscoop-cli's own; Scoop's `-f`/`--force` is another thing:
installing again the same version) it closes them once the new version is downloaded, updates the app and starts them
again as they were started: the same command line, from `current` instead of the old version's folder, in the same
working folder, as a child of the program that started them (Explorer, a terminal, …), with the user's environment as
it is now. Their windows are asked to close first. When one still shows a window 10 s later (it is asking something,
such as whether to save, or will not close while it is busy), none of the app's programs is ended and that app is not
updated: an app is never left half closed. Otherwise those still running are ended. Only programs with a window that the
app itself did not start are started again; a console program (from a terminal, or a server another program runs) is
closed and not started again, and the output says so.

```powershell
sco update * --restart
```
**Scheduled maintenance:** `sco schedule add` makes a task of yours in the Windows Task Scheduler (no administrator),
which runs with no window and leaves a log in `%LOCALAPPDATA%\rscoop\schedule` (the last 20):

```powershell
sco schedule add                                   # every day at 01:00: update (with --restart), cleanup, backup
sco schedule add --tasks update,cleanup --every weekly --day sunday --at 13:30 --no-restart
sco schedule add --every monthly --day 1 --tasks update,repair,backup,checkup
sco schedule show                                  # when, which steps, next and last run, result
sco schedule run                                   # the steps now, in this console
sco schedule rm
```

The steps: `update` (Scoop, the buckets and `update * --restart`, which goes on after an app that fails; without
`--restart` with `--no-restart`), `repair`
(`repair -k`, right after the update: what `status` still shows; with no one to ask, a broken folder is kept, but a
failed installation that cannot be installed again is left uninstalled, its persisted data kept, as `repair` does;
not in the default steps), `cleanup`
(`cleanup * -k`: old versions and outdated downloads), `backup` (`export -c` in
`%LOCALAPPDATA%\rscoop\backups\scoopfile-<date>.json`, the last 10; `import` brings them back) and `checkup`
(`checkup full`, its report in the log). Each step runs on its own, so one that fails does not stop the others.
`--every`: `daily`, `weekly` (`--day` `sunday`, `mon`…) or `monthly` (`--day 1`–`31`). If the PC is off at the
time, it runs as soon as it can (with a network), and then the programs of the apps updated close and open again in
front of you. Global apps are left out (they need an administrator). A task made by an older version stays as it was
(weekly, without `--restart`) until `sco schedule add` is run again.

**Scoop's SQLite cache** (`use_sqlite_cache`): `scoop.db` is kept as Scoop keeps it (`update`, `bucket add|rm`), and
`search` then looks in it as Scoop does (a part of the name, of a program or of a shortcut, not a regular expression);
`app@version` looks there first.

**Colours:** `sco config rscoop_color_output true` colours the tables (names, versions, what is held or failed), the
messages, the help and the report of the checks, on a terminal only (never with `--json` or `NO_COLOR`). Numbers and sizes are aligned to the right.

`--json` gives the data of every command done here, `--root PATH` chooses the installation and
`--lang en|pt|es` the language. The installation is the one Scoop would use: `--root`, `SCOOP`,
`root_path`, where the `scoop` on `PATH` is, then `~\scoop`; a portable `config.json` in the root
counts. `compare.ps1` compares the answers with the official Scoop.

`search` and `list` keep an index in `%LOCALAPPDATA%\rscoop\index.db` (SQLite) of what they read from each
manifest and from each app's installation data, by the file's size and time: only what changed is read
again (`search` over 5 000 manifests: 0.8 → 0.15 s). `RSCOOP_INDEX=0` turns it off.

### Times

Measured on 2026-11-29 with 0.3.7 against the official Scoop 0.6.0, in ms (median of three after one warm-up).
Columns 2–4: the default settings; 5–7: Scoop's performance settings (`aria2-enabled` with 16 connections and
`aria2-min-split-size 2M`, `use_sqlite_cache`, `use_external_7zip`, `use_lessmsi`, `use_git_history false`). Colours:
`rscoop_color_output` on and the output in colour.

**Commands that only read**, on an installation with 367 apps and 5,010 manifests, in a pwsh 7 session (`scoop` is
`scoop.ps1` in the session, `sco` goes through Scoop's shim; the settings from a copy of `config.json`):

| Command | Scoop | sco | sco, colours | Scoop, tweaks | sco, tweaks | sco, colours, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 13,737 | 398 | 293 | 11,887 | 365 | 366 |
| `list git` | 340 | 230 | 246 | 366 | 281 | 254 |
| `search ripgrep` | 2,362 | 196 | 196 | 359 | 221 | 232 |
| `search python` | 2,449 | 205 | 215 | 363 | 208 | 198 |
| `info git` | 990 | 580 | 550 | 1,079 | 587 | 589 |
| `cat git` | 368 | 128 | 142 | 370 | 147 | 135 |
| `status --local` | 29,019 | 662 | 726 | 30,579 | 713 | 706 |
| `status` | 31,687 | 2,664 | 2,646 | 34,185 | 2,929 | 2,899 |
| `which git` | 248 | 151 | 147 | 258 | 147 | 149 |
| `prefix git` | 220 | 128 | 130 | 226 | 153 | 135 |
| `depends git` | 362 | 130 | 132 | 384 | 144 | 139 |
| `bucket list` | 2,464 | 483 | 495 | 2,668 | 499 | 497 |
| `bucket known` | 223 | 129 | 128 | 260 | 134 | 132 |
| `cache show` | 258 | 138 | 134 | 267 | 143 | 136 |
| `config` | 223 | 125 | 131 | 225 | 130 | 135 |
| `config aria2-enabled` | 208 | 137 | 133 | 226 | 131 | 135 |
| `export` | 14,001 | 654 | 656 | 15,705 | 710 | 709 |
| `shim list` | 49,205 | 1,444 | 1,400 | 47,743 | 1,371 | 1,345 |
| `shim info git` | 317 | 247 | 260 | 317 | 252 | 257 |
| `alias list` | 245 | 132 | 131 | 259 | 130 | 134 |
| `checkup` | 267 | 144 | 134 | 262 | 130 | 136 |
| `help` | 517 | 127 | 132 | 513 | 163 | 129 |
| `help install` | 304 | 142 | 137 | 338 | 130 | 132 |
| `install -h` | 312 | 142 | 131 | 310 | 131 | 137 |
| `outdated` | — | 799 | 711 | — | 709 | 716 |
| `leaves` | — | 592 | 568 | — | 594 | 588 |
| `uses 7zip` | — | 468 | 460 | — | 439 | 430 |
| `size git` | — | 653 | 638 | — | 630 | 645 |
| `bucket unused` | — | 372 | 403 | — | 379 | 378 |
| `scoop which git` (handed to Scoop) ² | 259 | 1,292 | 1,314 | 270 | 1,280 | 1,322 |
| `checkup full` (first: 16,035) | — | 7,342 | 7,215 | — | — | — |

Commands only rscoop-cli has have no Scoop column. ² Handed to Scoop (`sco scoop …` always hands over): Scoop's time
plus starting pwsh and loading Scoop (~1 s); sco does not read nor change what Scoop writes, so colours change
nothing there. `checkup full` is rscoop-cli's own: the first run reads everything, the next ones use its cache.
Why some take longer: `status` asks every bucket's remote (`git fetch`, about 1 s each from GitHub; all at the same
time in sco, one after the other in Scoop); `outdated`, `leaves` and `uses` read the installation data of every
app (367 here); `size` adds up every file of the app, its persisted data and its downloads.

**Commands that write**, in Windows Sandbox (a new one for each column; the downloads from the cache, `bucket add`
is a `git clone`; the scenarios `bench` and `benchtuned` of `sandbox/sandbox.ps1`). The installation was the same
as Scoop's after every step:

| Command | Scoop | sco | sco, colours | Scoop, tweaks | sco, tweaks | sco, colours, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `install` (9 apps) | 8,082 | 9,346 | 7,951 | 7,298 | 8,312 | 8,443 |
| `update <4 apps> --force` | 3,193 | 4,221 | 4,090 | 2,794 | 4,082 | 4,235 |
| `reset *` | 2,520 | 337 | 315 | 2,786 | 342 | 373 |
| `uninstall` (3 apps with scripts) | 775 | 3,490 | 3,542 | 759 | 3,416 | 3,692 |
| `uninstall ditto --purge` | 216 | 110 | 112 | 186 | 110 | 112 |
| `import` (9 apps) | 20,301 | 19,906 | 18,349 | 17,424 | 20,104 | 21,618 |
| `install fzf@0.74.3` ¹ | 1,534 | 1,324 | 1,216 | 2,424 | 9,151 | 9,103 |
| `hold jq` | 70 | 31 | 41 | 59 | 26 | 36 |
| `unhold jq` | 72 | 31 | 30 | 57 | 32 | 29 |
| `config <name> <value>` | 149 | 37 | 29 | 42 | 25 | 46 |
| `config rm <name>` | 42 | 32 | 30 | 41 | 27 | 36 |
| `alias add` | 61 | 29 | 32 | 56 | 31 | 40 |
| `alias rm` | 45 | 32 | 31 | 48 | 27 | 44 |
| `shim add` | 64 | 34 | 33 | 64 | 32 | 38 |
| `shim rm` | 46 | 28 | 65 | 44 | 51 | 34 |
| `download jq` (cached) | 95 | 47 | 42 | 170 | 45 | 43 |
| `cache rm jq` | 62 | 62 | 34 | 118 | 31 | 39 |
| `cleanup *` | 122 | 34 | 33 | 156 | 34 | 78 |
| `bucket add versions` | 16,367 | 16,379 | 16,152 | 18,569 | 17,063 | 17,185 |
| `bucket rm versions` | 259 | 264 | 253 | 325 | 264 | 265 |
| `update` (buckets) | 4,487 | 967 | 1,204 | 2,380 | 1,270 | 1,193 |

¹ With `use_git_history false` (the tweaks), `app@version` is handed to Scoop (its `autoupdate`).

What is left in `install`, `update` and `uninstall` is starting one PowerShell for the extraction and the scripts,
which run in Scoop's own code (about 1 s on a PC, 3 s in Windows Sandbox); Scoop, already running in a session, does
not pay it. `bucket add` is the `git clone` of the bucket in both (the whole history, which `app@version` needs).

**Extraction.** What Scoop gives to 7-Zip (`.zip` with 7-Zip installed, `.7z`, `.tar.*`, `.gz`, `.xz`, `.zst`, `.iso`…) is extracted by rscoop-cli itself, with the same `7z.exe` and arguments; the scripts of a manifest run only when it has them. An app without scripts installs with no PowerShell (`install fzf@0.74.3` in Windows Sandbox: 1.3 s, Scoop 1.5 s).

**What sco hands to Scoop.** Always: `create`, `virustotal`, `shim alter`, `uninstall scoop`, a command sco does not
know, and `sco scoop <command>`. In `install`: manifests from a file or an address, `proxy`,
`show_manifest`, repairing a failed installation, downloads only Scoop makes (FTP, FossHub) and, with
`use_git_history false`, `app@version`. In `update`: a Scoop that is not a git repository, or another repository or
branch. Turning `use_sqlite_cache` on. And every command named in `rscoop_use_scoop` (`sco config rscoop_use_scoop
install,uninstall`). What handing over costs, in Windows Sandbox with `rscoop_use_scoop` set to
`install,update,uninstall,import,reset` (scenario `benchscoop`; the Scoop column is that of `bench`):

| Command | Scoop | sco, handed to Scoop |
|---|---:|---:|
| `install` (9 apps) | 8,082 | 12,877 |
| `update <4 apps> --force` | 3,193 | 7,209 |
| `reset *` | 2,520 | 6,739 |
| `uninstall` (3 apps with scripts) | 775 | 5,285 |
| `uninstall ditto --purge` | 216 | 5,156 |
| `import` (9 apps) | 20,301 | 24,095 |
| `install fzf@0.74.3` | 1,534 | 6,291 |
| `update` (buckets) | 4,487 | 6,353 |

Each handed-over command starts a new PowerShell and Scoop in it (3 to 5 s in Windows Sandbox, about 1 s on a PC),
which `scoop` typed in a session does not. More in [docs/rscoop.pt.md](../../docs/rscoop.pt.md) §20–25.

### The hook: Scoop in your session

`rscoop-cli` is a program of its own, and a program cannot run anything inside the session that called it: what it
hands to Scoop starts a new PowerShell with Scoop in it (about 1 s), and an app with scripts needs one for them.
`scoop` typed in a PowerShell session runs `scoop.ps1` in that session, which is already open. The hook removes the
difference: put this line in the PowerShell profile (`notepad $PROFILE` opens it):

```powershell
rscoop-cli hook | Out-String | Invoke-Expression
```

It defines the functions `scoop` and `sco` (in PowerShell a function goes before `sco.exe`, so `sco` keeps working as
it is typed). `sco` takes its options as the program does (`sco --version` is rscoop-cli's, `sco --fix` the check),
and `scoop` as Scoop does (`scoop --version` is Scoop's). They run rscoop-cli, which does what it does; what it would hand to Scoop it leaves to the function,
which runs Scoop in the session, with no new PowerShell. And `install`, `update`, `uninstall` and `import` go to Scoop
whole, in the session, when an app of the command has scripts: Scoop, already loaded, is faster there. The result is
the same as without the hook (Scoop is the one that does it, as when handing over). Not with `--root`, which the
function cannot pass to Scoop.

- **PowerShell 7 (pwsh) and Windows PowerShell 5.1**: the same. Each has its own profile
  (`Documents\PowerShell\Microsoft.PowerShell_profile.ps1` and
  `Documents\WindowsPowerShell\Microsoft.PowerShell_profile.ps1`); `$PROFILE` names the right one in each. With the
  hook Scoop runs in the edition of the session, as `scoop` would.
- **cmd, Git Bash and other terminals**: there are no functions, so `sco` is always `sco.exe`, and handing over starts
  a PowerShell, as without the hook. But there `scoop` is `scoop.cmd`, which starts one for every command: what sco
  hands over costs what `scoop` costs, and the rest is much faster.

**Commands that only read**, on the installation of the tables above (default settings, no colours; `scoop` is
`scoop.ps1` in the session, `sco` the shim, `sco, hook` the function), in ms; columns 2–4 in pwsh 7, 5–7 in Windows
PowerShell 5.1:

| Command | Scoop | sco | sco, hook | Scoop | sco | sco, hook |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 9,987 | 304 | 253 | 5,486 | 267 | 235 |
| `search ripgrep` | 2,521 | 205 | 156 | 2,431 | 191 | 146 |
| `info git` | 974 | 651 | 471 | 705 | 518 | 470 |
| `cat git` | 298 | 146 | 94 | 232 | 120 | 78 |
| `status --local` | 25,516 | 608 | 571 | 17,242 | 622 | 577 |
| `which git` | 184 | 123 | 84 | 169 | 140 | 89 |
| `prefix git` | 154 | 109 | 73 | 136 | 126 | 78 |
| `depends git` | 302 | 115 | 78 | 215 | 116 | 79 |
| `bucket list` | 2,172 | 445 | 406 | 2,562 | 437 | 406 |
| `bucket known` | 149 | 111 | 73 | 131 | 113 | 77 |
| `cache show` | 195 | 114 | 76 | 258 | 123 | 85 |
| `config` | 199 | 123 | 80 | 126 | 111 | 78 |
| `export` | 13,376 | 641 | 624 | 9,608 | 678 | 586 |
| `shim list` | 44,539 | 1,144 | 1,125 | 32,827 | 1,287 | 1,402 |
| `shim info git` | 230 | 208 | 217 | 187 | 215 | 174 |
| `alias list` | 161 | 117 | 82 | 142 | 115 | 78 |
| `checkup` | 204 | 123 | 80 | 161 | 134 | 78 |
| `help` | 455 | 124 | 85 | 442 | 119 | 76 |
| `help install` | 238 | 118 | 161 | 236 | 148 | 87 |
| `install -h` | 259 | 111 | 75 | 280 | 123 | 79 |
| `outdated` | — | 664 | 565 | — | 742 | 647 |
| `leaves` | — | 463 | 434 | — | 673 | 511 |
| `size git` | — | 541 | 505 | — | 560 | 511 |
| `sco scoop which git` (handed to Scoop) | 182 | 1,077 | 258 | 163 | 1,181 | 249 |

In cmd (`cmd /c …`, a new cmd each time, in ms):

| Command | `scoop` (scoop.cmd) | `sco` |
|---|---:|---:|
| `list` | 12,495 | 315 |
| `search ripgrep` | 3,921 | 231 |
| `which git` | 1,367 | 163 |
| `export` | 18,957 | 710 |
| `shim list` | 43,946 | 1,161 |
| `sco scoop which git` (handed to Scoop) | 1,653 | 1,095 |

**Commands that write**, in Windows Sandbox (Windows PowerShell 5.1; scenario `bench`, the installation the same as
Scoop's after every step), in ms:

| Command | Scoop | sco | sco, hook |
|---|---:|---:|---:|
| `install` (9 apps) | 8,082 | 9,346 | 6,699 |
| `update <4 apps> --force` | 3,193 | 4,221 | 2,185 |
| `reset *` | 2,520 | 337 | 263 |
| `uninstall` (3 apps with scripts) | 775 | 3,490 | 662 |
| `uninstall ditto --purge` | 216 | 110 | 51 |
| `import` (9 apps) | 20,301 | 19,906 | 12,573 |
| `install fzf@0.74.3` | 1,534 | 1,324 | 881 |
| `bucket add versions` | 16,367 | 16,379 | 13,397 |
| `update` (buckets) | 4,487 | 967 | 840 |

The hook gains about 40 ms on every command (no shim) and about 0.8 s on what is handed over; with it, rscoop-cli is
faster than Scoop in every row.

## Checking an installation

`rscoop-cli checkup full` (after Scoop's checkup), or rscoop-cli with only these options, validates a Scoop installation, wherever it lives, and reports what
is broken or still points to an old Scoop root — for example after moving Scoop from
`D:\Portable\scoop` to `E:\Portable\scoop`. By default it **changes nothing**: it only reads files
and the registry. With `--fix` it repairs what it can (see [Repairing](#repairing)).

A Rust port of the Python `scoop-check`, with the same checks, options and report, plus
two uses of SQLite to make it faster (see [Speed](#speed)).

## Running

```bat
rscoop-cli checkup full
rscoop-cli checkup full --lang pt --skip configs
rscoop-cli checkup full --help
rscoop-cli --json > report.json
```

The exit code is 0 when nothing was found, 1 when there are errors or warnings (or, with
`--fix`, when a repair failed), and 2 for wrong options.

### Options

| Option | What it does |
|---|---|
| `--root PATH` | Scoop root to check. By default: the `SCOOP` variable (process, user, machine), then `root_path` in `~\.config\scoop\config.json`, then `~\scoop`. |
| `--old-root PATH` | A previous root to look for (repeatable). Without it, other roots are still found from paths shaped like `X:\…\scoop\apps\…` (or `shims`, `persist`, `buckets`, `cache`, `modules`). |
| `--json` | JSON report instead of text. |
| `--checks LIST` / `--skip LIST` | Run only, or skip, some checks (comma-separated ids below). |
| `--max N` | Problems shown per check in the text report (default 50, `0` = all). JSON always has all. |
| `--config-depth N` | Folder depth searched for config files under `apps\*\current` (default 3). |
| `--persist-depth N` | Folder depth searched for config files under `persist` (default 5). |
| `--lang en\|pt\|es` | Report language (default: `RSCOOP_LANG`, then the Windows display language; English for others). |
| `--fix [LIST]` | Repair what can be repaired; optionally only some checks (`current`, `persist`, `shims`, `regfiles`, `configs`, `shortcuts`, `registry`, `env`). |
| `--dry-run` | Show the repairs `--fix` would make, without changing anything. |
| `--backup-dir PATH` | Where `--fix` keeps its backups (default `%LOCALAPPDATA%\rscoop\backup\<date-time>`). |
| `--no-cache` | Read every file again and leave the cache alone. |
| `-q`, `--quiet` | No progress lines on stderr. |

## Checks

| Id | What is checked |
|---|---|
| `roots` | Where the root comes from; `SCOOP` and `SCOOP_GLOBAL` (process, user, machine) and `root_path`/`global_path` in `config.json` point to existing folders; `SCOOP` and `root_path` agree. |
| `shims` | Every `<root>\shims\*.shim`, `*.cmd`, `*.ps1` and extension-less bash shim: the target exists and is not under another root; `.exe` and `.shim` come in pairs. Alternative shims (`x.shim.app`) are warnings. |
| `current` | `apps\<app>\current` is a junction to an existing version folder. An **empty `current` folder** (what a plain copy of the tree leaves instead of the junction) is an error, with the version folder it should point to. |
| `persist` | For each `persist` entry of the installed manifest: the folder is a junction (or the file a hard link) to `<root>\persist\<app>\…`. |
| `install` | Apps without `scoop-install.json`/`scoop-manifest.json` (or the older `install.json`/`manifest.json`) — the "Install failed" of `scoop list`; manifests no longer in their bucket; buckets that are missing or not git repositories. |
| `shortcuts` | `.lnk` files in the `Scoop Apps` Start menu folders (user and all users): target, working folder and icon. |
| `regfiles` | `.reg` files in `apps\*\current` (such as `install-context.reg`), which hold absolute paths written at install time. |
| `registry` | HKCU `Software\Classes`, `Run`, `RunOnce`, `App Paths` and `Uninstall`: values pointing inside another Scoop root, or to missing files (in `Classes` and `Uninstall` only missing files under the Scoop root count). |
| `env` | User and machine variables (from the registry): every `PATH` entry and every variable that looks like a path exists and is not under another root; the shims folder is in `PATH`. |
| `configs` | Text config files (`.ini`, `.json`, `.cfg`, `.conf`, `.xml`, `.toml`, `.yaml`, `gitconfig`, …, up to 512 KB) in `apps\*\current` and `persist` with a path inside another root or a missing path under the current one. |

The global root (`SCOOP_GLOBAL`, `global_path` or `%ProgramData%\scoop`) counts as a
current root; its apps, shims and persist folder are checked too when it exists.

## Speed

On a first run almost all the time goes into opening some 30 000 small files — and the
antivirus reads each one on its first open. rscoop-cli keeps a cache in
`%LOCALAPPDATA%\rscoop\cache.db` (SQLite): for each shim, shortcut, install/manifest JSON,
`.reg` and config file, its size, its modification time and what was read from it (for
config files only the paths found in them). A file whose size and time did not change is
not opened again; whether the paths exist is always checked anew. Rows unused for 30 days
are dropped. `--no-cache` turns it off.

When Scoop's `use_sqlite_cache` is on, the `install` check also reads Scoop's own
`scoop.db` (the manifests of every bucket) with one query; an app missing there is still
looked up in its bucket folder, since that database can lag behind.

On the installation it was written for (1 500 apps, 28 000 config files, a hard disk):

| | First run | Next runs |
|---|---|---|
| Python `scoop-check` | 264 s | 264 s |
| rscoop-cli | 261 s | 17 s |

The config files are read on several threads. The first run is bound by the disk and the
antivirus, like the Python version.

## Repairing

```bat
rscoop-cli --fix --dry-run
rscoop-cli --fix
```

Run `--dry-run` first to see the list. `--fix` then repairs, in this order:

| Check | Repair |
|---|---|
| `current` | An empty `current` folder or a broken junction becomes a junction to the newest version folder. |
| `persist` | A missing or wrongly linked persisted item becomes a junction (folder) or hard link (file) to `<root>\persist\<app>\…`, when that exists. Real files or folders in the way are left alone. |
| `shims`, `regfiles`, `configs` | The old root is replaced by the current one in the text, in all its spellings (`\`, `/` and the escaped `\\` of JSON and `.reg` files); the encoding (UTF-8, UTF-16, BOM, Windows-1252) and a read-only attribute are kept. |
| `shortcuts` | The shortcut is re-created through `WScript.Shell` with the old root replaced in target, arguments, working folder and icon. (Changing only the target leaves the old path inside the file's LinkInfo, which is what `scoop reset` does.) Shortcuts WScript cannot read are left alone. |
| `registry`, `env` | HKCU values and user/machine variables: the old root is replaced, keeping the value type. Machine variables need an administrator prompt. Running programs are told that the environment changed. |

Every changed file is copied to the backup folder first (under a folder named after its
drive), and changed registry values are written to `registry.json` there with their old
and new values. Missing files that are not in another root cannot be repaired
automatically; they stay in the report. Run rscoop-cli again afterwards to see what is left.

## Tests

```powershell
./dev.ps1 test -p rscoop-cli
```

The tests build a fake Scoop tree (junctions, hard links, shims, shortcuts, `.reg` and
config files) under `target\rscoop-tests` and use an in-memory registry; the real
registry is never read or written.

## Languages

The texts live in `src/strings.txt`: one row per key with the English, European
Portuguese and Spanish texts, separated by tabs.

## Linux

Scoop is Windows only: on Linux rscoop-cli only says so.
