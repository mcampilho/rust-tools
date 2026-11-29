# rscoop-cli

*Read this in [Portuguese](README.pt.md).*

[Scoop](https://scoop.sh), faster. It works on the same installation as Scoop: rscoop-cli does itself
every command of Scoop but `create`, `virustotal` and `shim alter`, which it hands to Scoop, so it can be
used in place of `scoop`. **Which commands Scoop does is your choice**: the setting
`rscoop_use_scoop` (`sco config rscoop_use_scoop install,uninstall`) lists the ones to hand to Scoop, and
`RSCOOP_NATIVE=0` hands it every command that installs or removes apps. The plan for the rest is in
[docs/rscoop.pt.md](../../docs/rscoop.pt.md).

Without a command it does what it did before: it **validates the installation**. One 3.5 MB
executable; texts in English, Portuguese and Spanish.

## Commands

```bat
rscoop-cli list
rscoop-cli search ripgrep
rscoop-cli update
rscoop-cli status
rscoop-cli install ripgrep
```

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
| `install <app…> [-giksu]`, `update <app…>\|* [-gfiksq]`, `import <scoopfile.json>`, `reset <app…>\|*`, `uninstall <app…> [-g] [-p]` | Install, update, import, reset and remove apps; compared with Scoop in Windows Sandbox (user and global apps, `no_junction`, `use_isolated_path`, installers). The extraction and the scripts of manifests run in Scoop's own code; `app@version` comes from the bucket's git history; manifests from a file or an address stay Scoop's. |
| `outdated`, `leaves`, `uses <app>`, `size [app…]`, `bucket unused` | Not in Scoop: the apps behind their bucket, those nothing needs, those that need an app, what each takes, buckets nothing came from. |

**Where it is more careful than Scoop:** `bucket rm` only takes the name of a bucket (`bucket rm ..`
would remove the installation); `cleanup` removes nothing when the current version cannot be told, and
never goes through a link into `persist`. **What it leaves to Scoop:** an update that would reset
Scoop's own repository (another repository or branch, no git), turning the SQLite cache on, manifests
from a file or a web address, and downloads through a proxy, FTP or FossHub. The help of each command
(`sco install -h`, `sco help install`) is Scoop's, read by rscoop-cli from the command's script as Scoop reads it.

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

Measured on 2026-11-29 with 0.3.6 against the official Scoop 0.6.0, in ms (median of three after one warm-up).
Columns 2–4: the default settings; 5–7: Scoop's performance settings (`aria2-enabled` with 16 connections and
`aria2-min-split-size 2M`, `use_sqlite_cache`, `use_external_7zip`, `use_lessmsi`, `use_git_history false`). Colours:
`rscoop_color_output` on and the output in colour.

**Commands that only read**, on an installation with 367 apps and 5,010 manifests, in a pwsh 7 session (`scoop` is
`scoop.ps1` in the session, `sco` goes through Scoop's shim; the settings from a copy of `config.json`):

| Command | Scoop | sco | sco, colours | Scoop, tweaks | sco, tweaks | sco, colours, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `list` | 11,033 | 358 | 398 | 10,013 | 286 | 289 |
| `list git` | 381 | 232 | 237 | 315 | 227 | 229 |
| `search ripgrep` | 2,414 | 191 | 193 | 324 | 178 | 180 |
| `search python` | 2,240 | 195 | 222 | 326 | 181 | 199 |
| `info git` | 943 | 514 | 517 | 917 | 506 | 505 |
| `cat git` | 338 | 121 | 120 | 310 | 119 | 123 |
| `status --local` | 26,737 | 628 | 626 | 26,612 | 626 | 628 |
| `status` | 29,804 | 2,584 | 2,610 | 29,838 | 2,571 | 2,565 |
| `which git` | 235 | 134 | 130 | 228 | 135 | 130 |
| `prefix git` | 204 | 117 | 123 | 200 | 118 | 117 |
| `depends git` | 366 | 122 | 124 | 396 | 122 | 120 |
| `bucket list` | 2,287 | 454 | 463 | 2,311 | 459 | 450 |
| `bucket known` | 199 | 119 | 118 | 222 | 116 | 119 |
| `cache show` | 254 | 120 | 120 | 226 | 122 | 121 |
| `config` | 201 | 116 | 117 | 189 | 121 | 115 |
| `config aria2-enabled` | 196 | 115 | 116 | 194 | 118 | 116 |
| `export` | 13,336 | 639 | 606 | 13,430 | 625 | 612 |
| `shim list` | 41,362 | 1,145 | 1,171 | 41,809 | 1,206 | 1,171 |
| `shim info git` | 275 | 213 | 217 | 277 | 216 | 219 |
| `alias list` | 204 | 116 | 117 | 205 | 116 | 121 |
| `checkup` | 235 | 117 | 124 | 232 | 119 | 119 |
| `help` | 438 | 117 | 115 | 459 | 116 | 137 |
| `help install` | 260 | 117 | 121 | 281 | 118 | 119 |
| `install -h` | 268 | 116 | 116 | 261 | 119 | 118 |
| `outdated` | — | 638 | 610 | — | 611 | 694 |
| `leaves` | — | 475 | 483 | — | 474 | 466 |
| `uses 7zip` | — | 386 | 383 | — | 356 | 356 |
| `size git` | — | 544 | 569 | — | 555 | 545 |
| `bucket unused` | — | 314 | 317 | — | 315 | 314 |
| `scoop which git` (handed to Scoop) ² | 218 | 1,138 | 1,161 | 219 | 1,139 | 1,156 |
| `checkup full` (first: 12,777) | — | 6,398 | 6,396 | — | — | — |

Commands only rscoop-cli has have no Scoop column. ² Handed to Scoop (`sco scoop …` always hands over): Scoop's time
plus starting pwsh and loading Scoop (~0.9 s); sco does not read nor change what Scoop writes, so colours change
nothing there. `checkup full` is rscoop-cli's own: the first run reads everything, the next ones use its cache.
Why some take longer: `status` asks every bucket's remote (`git fetch`, about 1 s each from GitHub; all at the same
time in sco, one after the other in Scoop); `outdated`, `leaves` and `uses` read the installation data of every
app (367 here); `size` adds up every file of the app, its persisted data and its downloads.

**Commands that write**, in Windows Sandbox (a new one for each column; the downloads from the cache, `bucket add`
is a `git clone`; the scenarios `bench` and `benchtuned` of `sandbox/sandbox.ps1`). The installation was the same
as Scoop's after every step:

| Command | Scoop | sco | sco, colours | Scoop, tweaks | sco, tweaks | sco, colours, tweaks |
|---|---:|---:|---:|---:|---:|---:|
| `install` (9 apps) | 7,256 | 8,857 | 8,544 | 6,725 | 8,109 | 8,088 |
| `update <4 apps> --force` | 2,912 | 4,126 | 4,344 | 2,596 | 4,164 | 4,107 |
| `reset *` | 2,325 | 379 | 283 | 2,607 | 289 | 307 |
| `uninstall` (3 apps with scripts) | 746 | 3,056 | 3,419 | 704 | 3,087 | 3,101 |
| `uninstall ditto --purge` | 188 | 111 | 128 | 161 | 114 | 114 |
| `import` (9 apps) | 18,279 | 20,476 | 16,468 | 15,090 | 18,160 | 18,520 |
| `install fzf@0.74.3` ¹ | 1,385 | 4,172 | 4,537 | 2,281 | 7,011 | 6,737 |
| `hold jq` | 45 | 26 | 29 | 65 | 22 | 29 |
| `unhold jq` | 47 | 22 | 24 | 63 | 27 | 29 |
| `config <name> <value>` | 36 | 28 | 22 | 44 | 23 | 24 |
| `config rm <name>` | 37 | 23 | 23 | 48 | 27 | 22 |
| `alias add` | 47 | 24 | 22 | 60 | 47 | 26 |
| `alias rm` | 38 | 20 | 26 | 60 | 26 | 25 |
| `shim add` | 52 | 25 | 23 | 67 | 25 | 31 |
| `shim rm` | 41 | 22 | 29 | 52 | 25 | 24 |
| `download jq` (cached) | 75 | 55 | 41 | 172 | 35 | 36 |
| `cache rm jq` | 65 | 26 | 25 | 119 | 27 | 24 |
| `cleanup *` | 98 | 25 | 31 | 149 | 29 | 30 |
| `bucket add versions` | 14,615 | 14,505 | 14,627 | 16,513 | 14,566 | 14,392 |
| `bucket rm versions` | 234 | 202 | 266 | 244 | 310 | 256 |
| `update` (buckets) | 4,046 | 946 | 906 | 2,060 | 1,062 | 1,028 |

¹ With `use_git_history false` (the tweaks), `app@version` is handed to Scoop (its `autoupdate`).

What is left in `install`, `update` and `uninstall` is starting one PowerShell for the extraction and the scripts,
which run in Scoop's own code (about 1 s on a PC, 3 s in Windows Sandbox); Scoop, already running in a session, does
not pay it. `bucket add` is the `git clone` of the bucket in both (the whole history, which `app@version` needs).

**Extraction.** What Scoop gives to 7-Zip (`.zip` with 7-Zip installed, `.7z`, `.tar.*`, `.gz`, `.xz`, `.zst`, `.iso`…) is extracted by rscoop-cli itself, with the same `7z.exe` and arguments; the scripts of a manifest run only when it has them. An app without scripts installs with no PowerShell (`install fzf@0.74.3` in Windows Sandbox: 1.2 s, Scoop 2.2 s).

**What sco hands to Scoop.** Always: `create`, `virustotal`, `shim alter`, `uninstall scoop`, a command sco does not
know, and `sco scoop <command>`. In `install`: manifests from a file or an address, `proxy`,
`show_manifest`, repairing a failed installation, downloads only Scoop makes (FTP, FossHub) and, with
`use_git_history false`, `app@version`. In `update`: a Scoop that is not a git repository, or another repository or
branch. Turning `use_sqlite_cache` on. And every command named in `rscoop_use_scoop` (`sco config rscoop_use_scoop
install,uninstall`). What handing over costs, in Windows Sandbox with `rscoop_use_scoop` set to
`install,update,uninstall,import,reset` (scenario `benchscoop`; the Scoop column is that of `bench`):

| Command | Scoop | sco, handed to Scoop |
|---|---:|---:|
| `install` (9 apps) | 7,256 | 12,764 |
| `update <4 apps> --force` | 2,912 | 6,658 |
| `reset *` | 2,325 | 6,044 |
| `uninstall` (3 apps with scripts) | 746 | 3,637 |
| `uninstall ditto --purge` | 188 | 4,348 |
| `import` (9 apps) | 18,279 | 20,408 |
| `install fzf@0.74.3` | 1,385 | 5,239 |
| `update` (buckets) | 4,046 | 6,074 |

Each handed-over command starts a new PowerShell and Scoop in it (3 to 4 s in Windows Sandbox, about 1 s on a PC),
which `scoop` typed in a session does not. More in [docs/rscoop.pt.md](../../docs/rscoop.pt.md) §20–23.

## Checking an installation

Without a command, rscoop-cli validates a Scoop installation, wherever it lives, and reports what
is broken or still points to an old Scoop root — for example after moving Scoop from
`D:\Portable\scoop` to `E:\Portable\scoop`. By default it **changes nothing**: it only reads files
and the registry. With `--fix` it repairs what it can (see [Repairing](#repairing)).

A Rust port of the Python `scoop-check`, with the same checks, options and report, plus
two uses of SQLite to make it faster (see [Speed](#speed)).

## Running

```bat
rscoop-cli
rscoop-cli --lang pt --skip configs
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
