# rcare

Windows maintenance in one window, written in Rust (Windows only, in progress).

[Versão portuguesa](README.pt.md)

rcare is part of [rust-tools](../../README.md). It gathers what several of the
small tools do, so that nothing has to be opened several times with
administrator rights. The plan, with what is left out on purpose and why, is in
[docs/rcare.md](../../docs/rcare.md). Commands below run from the repository
root.

## Use

```text
rcare
```

A sidebar on the left chooses the page; the **Sidebar** button (or Ctrl+B, or
View › Collapse Sidebar) shows only the icons. To the right of it is the page
as the small tool shows it, and the menus are the window's (File, View, Help)
plus the page's own (Edit, Mark…): each page brings the menus of its small tool, minus what the window has once
(Exit, theme, language, help).

Pages so far:

| Page | The small tool | What it does |
| --- | --- | --- |
| System Maintenance | – (rcare's own) | The checks in one go (F5): junk, Windows' traces (Privacy Sweep), broken shortcuts, invalid registry entries, programs with a problem, and what Windows says about each drive; each row opens the page that fixes it. Nothing is changed there |
| Custom Clean | – (rcare's own) | Junk, duplicate and large files (100 MB or more) of a folder in one look, with a button to review each in its page; F5 analyses. Nothing is deleted there |
| Disk Cleaner | [rclean](../rclean/README.md) | Temporary files, browser and package manager caches, broken shortcuts, invalid registry entries |
| Duplicate Files | [rdup](../rdup/README.md) | Files and folders with the same contents on several drives and folders at once |
| Large Files | [rsize](../rsize/README.md) | What takes the space on a drive or in a folder: list, file types, treemap, pie, rings |
| Speed Up | – (rcare's own) | Windows' Game Mode, the memory (free the standby list as administrator), the processor, and the programs open: those ticked are asked to close, as their close button does |
| Startup Optimizer | – (rcare's own) | What starts with Windows, with a switch each: turned off as Task Manager does it, so it can be turned on again and nothing is deleted. Items of every user need administrator rights |
| Program Deactivator | – (rcare's own) | Services of other companies that start with Windows, with a switch each: turned off, a service starts only when needed (Manual); how it started is kept in a copy to turn it on again, and a Windows restore point is asked for first. Needs administrator rights to change |
| Extensions | – (rcare's own) | What is added to Chrome, Edge, Brave, Vivaldi, Opera, Chromium and Firefox, by profile, on or off, and who installed it; opens the browser's own extensions page, where it is turned off or removed. Changes nothing itself |
| Registry Cleaner | – (rcare's own, with rclean's engine) | Registry entries that name what is gone, by category, saved to a `.reg` file before they are deleted (as administrator, a Windows restore point is asked for too); COM classes and services only shown; the size of the registry's files |
| Protect System | – (rcare's own) | The antivirus and firewall as Windows reports them (other companies' included), Microsoft Defender and the Windows Firewall's profiles; a quick scan, new definitions and turning on what is off, all through Windows' own tools |
| Internet Booster | – (rcare's own) | Windows' TCP values, with those changed by other tools put back to Windows' own, and each connection's DNS: automatic or Cloudflare, Quad9, Google. Each change keeps a `.cmd` copy that puts back what was there |
| Privacy Sweep | – (rcare's own) | The traces Windows keeps: recent documents, the Run box, Explorer's history, the open and save dialogs, jump lists, the clipboard. Registry ones are saved to a `.reg` file first; never the browsers' history, cookies or passwords |
| System Information | – (rcare's own) | Windows, the computer, graphics, the drives' health, devices with a problem and the battery; Fast Startup, and Windows' own Default Apps and Driver Updates pages; Copy puts it all on the clipboard |
| Repair | – (rcare's own) | Windows' own repair tools, one at a time, with their output as it comes: SFC, DISM, chkdsk (a scan of each drive, and fixing the errors it finds) and repairing the Start menu |
| Scheduler | – (rcare's own) | SFC, DISM, a check of the drives and cleaning the junk ticked, daily, weekly or monthly at a set time, through Windows' Task Scheduler (even with rcare closed); the last runs and a log |
| Processes | – (rcare's own) | Every process with its processor use, memory and program, read every 2 seconds; one can be ended after a question (never one Windows needs). Auto Shutdown: shut down or restart in a while or at a time, by Windows' own timer (even with rcare closed), and called off with one button |
| Telemetry and AI | – (rcare's own) | Switches for what Windows sends to Microsoft or keeps for its AI: optional diagnostic data, feedback requests, the advertising ID, the activity history, tailored experiences, learning from typing, Windows Copilot and Recall's snapshots. Only settings Microsoft documents; what the registry had is kept, and turning one on puts exactly that back (the snapshots Windows deletes do not come back, and the question says so). The new Copilot app is uninstalled in Uninstall Apps |
| Context Menu Manager | – (rcare's own) | What programs add to Explorer's right-click menu (commands and shell extensions), each with a switch: turning one off deletes nothing, so it can be turned on again. Windows' own entries are left out |
| File Tools | – (rcare's own) | The empty folders under a folder, sent to the Recycle Bin; and the File Shredder: files overwritten with random bytes, renamed and deleted, so undelete tools find nothing (on an SSD it is not a guarantee) |
| Uninstall Apps | [rinst](../rinst/README.md) | The programs of every user and source, uninstalled one after another, and their leftovers |

Next:
system tools (see the plan). The small tools
stay as they are: the pages are shared code, so a fix is made once.

Settings (theme, language, window, sidebar, the page shown, the boxes ticked)
are in `%APPDATA%\rcare`, or next to the program when a file named
`rcare.portable` exists there.

**Columns:** in the lists (the cleaner, duplicates, disk space, uninstall, processes, startup, services, extensions, context menu), drag the line between two column titles to widen or narrow a column; the other columns move to make room; with Shift held, only the two columns at the line change and the others stay where they are. A double click on the line puts it back to its own width. The widths are kept in the settings.

Questions (removing, quitting while work goes on, updates) are drawn in the window, in its theme, rather than in Windows' own message boxes.

## Build

```powershell
./dev.ps1 build --release -p rcare
./dev.ps1 test -p rcare
./dev.ps1 test -p rcare --test screens '--' --ignored   # apps/rcare/target/screens/*.png
```

Profile `release`: it is not built for size.

rcare starts as administrator: Windows asks first, since most fixes need it. `--user` starts it
without asking (and if Windows' prompt is refused, rcare starts without the rights too); File › Restart
as Administrator gives them later. As administrator, Windows does not let files be dropped on the window
from Explorer: use the folder dialogs, or `--user`.

Command line: `rcare [--user] [--tray] [--new-window] [folder]`; `rcare --run sfc,dism,chkdsk,clean` is what a schedule runs (no window). A folder opens Custom
Clean on it, analysed. `--tray` stays in the notification area, without administrator rights (no prompt at every sign-in; File ›
Windows Integration › Start with Windows starts it this way); File › Windows
Integration › Explorer Context Menu adds "Analyze with rcare" to folders and
drives (or `--register` / `--unregister`).

## Not yet

Nothing from the plan: see what was left for later in [docs/rcare.md](../../docs/rcare.md).

Released since 0.1.0 (2026-11-23), also in the Scoop bucket: `scoop install rcare`.
