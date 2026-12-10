# rpause

A portable program pauser for Windows and Linux, written in Rust. It closes
or suspends the programs you choose for a while, so they do not get in the
way of something else, and starts them again afterwards, all or some, as
they were.

[Versão portuguesa](README.pt.md)

rpause is part of [rust-tools](../../README.md). Commands below run from the
repository root.

`rpause.exe` is a single 1.9 MB executable: no installer, no runtime, no DLLs
beyond those that ship with Windows. It makes no network connections and has
no telemetry (only **Help › Check for Updates…**, when you choose it).

## Use

```text
rpause [--tray] [--new-window] [--admin]
```

rpause lists the programs running, one row per program (a browser's dozens
of processes are one row), grouped by kind: browsers, consoles, editors and
IDEs, office and mail, chat and calls, media and graphics, games, cloud sync
and others. The buttons above the list tick a whole kind; the boxes tick one
program. Programs without a window (background helpers) are listed with
**View › Show Background Programs**.

- **KILL PROCESSES** (Ctrl+K) asks the programs ticked to close, as their
  close button would. Each row turns red as its program ends. A program that
  asks something (whether to save) is left open; one that does not end in
  10 seconds stays in the list as *Did not close* and, once it ends, as
  closed, ready to start again. **Edit › End Now…** (Ctrl+Shift+K) ends them
  at once, without asking them.
- **SUSPEND PROCESSES** (Ctrl+P) stops every process of the programs ticked
  without closing them: they keep their memory and windows, and use no
  processor.
- **RESTART PROCESSES** (Ctrl+R) starts the programs paused again: those
  ticked, or all of them when none is ticked. A closed program is started
  with the same command line, in the same folder, by the same parent when it
  is still running, and with the rights it had: a program of yours as you,
  never as administrator because rpause is; one that ran as administrator as
  administrator (rpause must be too). A suspended one runs again. Each row
  turns green.
- **Edit › Forget the Closed Ones…** drops the programs closed without
  starting them.

Before a program is closed, how it was started is written to `paused.txt` in
the settings folder, so it can be started again even after rpause, or the
computer, was restarted. Only the first process of each program is started
again: a browser starts its own helpers.

Never listed: the system's processes, security software (antivirus,
firewall), rpause itself and, unless **View › Show Windows Explorer** is on,
the desktop's shell.

**Administrator (Windows):** **File › Restart as Administrator**, or
`rpause --admin`, opens rpause again elevated (Windows asks first; a standard
user types an administrator's password, and rpause still treats the
desktop's user as the owner of their programs and keeps that user's
settings). Without it the window lists the programs only, and those run as
administrator are listed as *Administrator only* and cannot be ticked. As
administrator, other users' programs can be paused too (never the system's,
in the Windows folder), and the window has a second pane, below the
programs, for the services.

**Services (Windows, as administrator):** the lower pane lists the services
running that can be stopped: those of other companies, and a short list of Windows
services that can safely stop for a while (search, printing, updates,
telemetry, Xbox, fax…). Never the base of Windows (RPC, networking,
sessions…) nor security software. The pane has its own bar of buttons:
**STOP SERVICES** (Ctrl+Shift+S) stops the services ticked (and first those
running that need them, started again after them); **RESTART SERVICES**
(Ctrl+Shift+R) starts them again. The programs' buttons leave them alone,
and a service's process is never suspended nor ended.
**View › Show Services** hides the pane.

The details panel (on a wide window) shows the selected program's path, the
command line it will be started with (or the service's name), and its
processes.

**Resident mode:** `rpause --tray` starts hidden in the notification area.
Launching rpause again or clicking the tray icon shows the window; closing
the window only hides it. Quit from the tray icon's menu or File › Exit.
`--new-window` opens a separate window even when rpause is resident.
**File › Start with Windows** (Start When I Log In on Linux) starts it this
way with the session.

Settings are stored in `%APPDATA%\rpause` (Windows) or `~/.config/rpause`
(Linux), or next to the program when a file named `rpause.portable` exists
there.

## Keyboard

| Keys | Does |
| --- | --- |
| F5 | Refresh |
| Ctrl+K | Kill processes |
| Ctrl+P | Suspend processes |
| Ctrl+R | Restart processes |
| Ctrl+Shift+K | End now |
| Ctrl+Shift+S | Stop services |
| Ctrl+Shift+R | Restart services |
| Ctrl+A / Ctrl+Shift+A | Tick / untick everything |
| Space | Tick the row selected |
| Ctrl+E | Open the folder |
| Ctrl+Shift+C | Copy the details |

## Build

```powershell
./dev.ps1 build --profile release-small -p rpause
./dev.ps1 test -p rpause
```

## Languages

English, British English, German, Spanish, French, Italian, Japanese,
Brazilian and European Portuguese, Simplified Chinese (**View › Display
Language**).

## License

MIT.
