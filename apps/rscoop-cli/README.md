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
| `bucket list\|known\|add\|rm`, `config [name [value]]`, `alias add\|rm\|list` | Buckets, settings and aliases. |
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

On an installation with 367 apps and 5,010 manifests (0.3.2, median of three, `sco` through Scoop's shim):

| | Scoop | rscoop-cli |
|---|---:|---:|
| `list` | 10.5 s | 0.33 s |
| `status --local` | 27.5 s | 0.73 s |
| `search ripgrep` | 2.4 s | 0.23 s |
| `export` | 13.7 s | 0.67 s |
| `shim list` | 41.9 s | 1.14 s |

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
