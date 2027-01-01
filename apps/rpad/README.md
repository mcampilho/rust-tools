# rpad

A portable text and code editor for Windows and [Linux](#linux),
written in Rust. `rpad.exe` is one executable of about 5 MB with no installer, no runtime
and no DLLs beyond those that ship with Windows. It has no
telemetry and goes online only when you choose Help › Check for Updates (GitHub).

rpad takes ideas from the classic Windows text editors (tabs, encodings and
line endings, search and replace, text tools, XML helpers), but its code,
icon and artwork are its own.

[Versão portuguesa](README.pt.md)

rpad is part of [rust-tools](../../README.md). Commands below run from the
repository root.

## Build

Requirements: Rust 1.88+ with the MSVC target (`x86_64-pc-windows-msvc`) and
the MSVC Build Tools (linker and `rc.exe`).

```powershell
# With the Build Tools on PATH (a "Developer PowerShell"):
cargo build --profile release-small -p rpad

# Or with portable Build Tools: dev.ps1 first loads the environment from
# $env:RUST_TOOLS_MSVC_ENV, or from \Portable\Tools\dev\msvc on E: or D:.
./dev.ps1 build --profile release-small -p rpad
./dev.ps1 test -p rpad
./dev.ps1 clippy -p rpad --all-targets
```

The output is `target\release-small\rpad.exe`. The `release-small` profile (see
the root `Cargo.toml`) aborts on panic, which makes the exe about 20% smaller;
crash recovery does not depend on it. The C runtime is statically linked
(`.cargo/config.toml`), and the icon, version info and the application
manifest are embedded by `build.rs`. The manifest enables Common Controls 6,
per-monitor DPI awareness v2 and long paths.

## Run

```
rpad [--tray] [--new-window] [files...]
rpad --register | --associate | --unregister
```

`rpad --help` prints the options in the console it was typed in; started
without one (from Run, for example), rpad opens and shows them in its window.

- Files on the command line are opened in tabs. A file that does not exist
  yet opens as an empty tab and is only created when you save it.
- `file:line`, `file:line:column` and `file(line,column)`, as compilers write
  them, open the file at that place: `rpad src\main.rs:120:8`.
- By default a second `rpad` call hands its files to the running window
  (Tools › Preferences › Open Files in the Existing Window). `--new-window` starts a separate window.
- Drag and drop files onto the window to open them.

### Resident mode (`--tray`)

`rpad --tray` starts rpad hidden in the notification area (system tray) for
instant access:

- Clicking the tray icon, or starting `rpad` again (with or without files),
  shows the window immediately; files are opened in it.
- Closing the window (or closing the last tab when it is set to close the
  window) only hides it. Open documents, including unsaved ones, stay as
  they are, and recovery data and settings are written when it hides.
- To quit, use the tray icon's menu (right-click › Exit) or File › Exit.
  The usual rules apply: with recovery on, unsaved text is kept for the
  next start; with recovery off, rpad asks about unsaved documents.
- Hidden, rpad uses about 20-30 MB and no CPU.

**File › Windows Integration › Start with Windows** (Tools › Preferences ›
Start When I Log In on Linux) starts it this way with the session, for the current user only
(the Run key, or `~/.config/autostart/rpad.desktop`); choosing it again turns
it off. It stays hidden even when the window was last maximized.

### Explorer integration

File › Windows Integration, or the command line. Everything is written for
the current user only (no administrator rights) and points to the
`rpad.exe` you run it from:

- *Explorer Context Menu* / `--register`: adds "Edit with rpad" to the
  right-click menu of text, Markdown, configuration (`.ini`, `.inf`, `.url`,
  `.toml`, `.json`, `.jsonl`, `.yaml`, `.env`, `.properties`, `.reg`...), text (`.nfo`, `.rst`, `.adoc`, `.tex`,
  `.rtf`, `.srt`, `.vtt`, `.ics`, `.vcf`, `.csv`, `.tsv`), XML (`.html`, `.svg`) and source files (`.rs`, `.py`, `.js`,
  `.c`, `.cs`, `.php`, `.rb`, `.lua`, `.ps1`, `.sh`...), and rpad to their "Open with" list.
  Unchecking it (or `--unregister`) removes everything rpad added, including
  defaults, and restores the previous ones.
- *Set as Default Editor* opens a panel with every type and the program that
  opens each one now. Tick the types rpad should open and press **Apply**:
  rpad becomes their default (and is registered in Windows' Default apps); a
  type you untick gets its previous program back. Windows protects the
  defaults you chose yourself (marked "your choice") and rpad never overrides
  them: the **Open with…** button of a type opens Windows' own window, where
  you pick rpad and "Always". **Default apps…** opens Windows Settings.
  `--associate` does the same for every type but `.url` (a double click on
  an Internet shortcut should open the browser). `.bat` and `.cmd` are run when
  opened, so rpad never becomes their default (they keep only the right-click
  entry); an earlier version did, and Apply (or `--associate`) now gives them back
  to Windows.

If you move `rpad.exe`, the menu item shows unchecked; check it again to
point the entries at the new location.

### Replacing Windows Notepad

Two ways, both under File › Windows Integration:

- *Replace Windows Notepad* is the light one: for the **current user only, no
  administrator rights**. It sets the default value of
  `HKCU\…\App Paths\notepad.exe` to `rpad.exe`, which is where Windows looks
  first when something asks the shell to open "notepad": Win+R, the Start
  menu, and most programs' "open with Notepad". A program that starts
  `C:\Windows\notepad.exe` by its path, and the command line, still get
  Notepad. Choosing it again gives Notepad back (so does `--unregister`).
  It is a plain per-user registration, the kind antivirus programs do not mind.
- *Replace Notepad for All Programs (Administrator)* catches those too, as
  Notepad3 and Notepad++ can. It is a **machine-wide** setting (the Image File
  Execution Options key of `notepad.exe` in HKLM, 64- and 32-bit views), so
  Windows asks for administrator rights (a copy of rpad is started for that:
  `--replace-notepad`), and rpad first asks you to confirm. **Antivirus
  programs with behaviour monitoring may block it**: it is a technique
  malware uses too, and rpad is not signed (Bitdefender's Advanced Threat
  Defense did block it and put `rpad.exe` in quarantine; it needs an
  exception). Use the light one unless you need this.

Notepad's command line is understood in both: its switches (`/p`…)
are ignored, the rest of the line is the file (spaces and all), a name without
extension opens `name.txt` if that exists, and a file that does not exist opens
as an empty tab to create. Choosing an item again (or `--restore-notepad` for
the machine-wide one, which also asks for rights) gives Notepad back and removes
the key; another editor's setting is never touched. If you move or delete
`rpad.exe`, **Notepad will not start from there** (with the machine-wide one,
not at all) until you restore it or choose the item again from the new place.

### Interface language

The interface is available in German (de-DE), English (en-GB, en-US),
Spanish (es-ES), French (fr-FR), Italian (it-IT), Japanese (ja-JP),
Portuguese (pt-BR, pt-PT) and Simplified Chinese (zh-CN). By default it
follows the Windows display language (other languages use English);
View › Display Language changes it immediately, including the menus.

### Portable mode and data

Settings, the session, crash-recovery files, local history, snippets, macros and
keyboard shortcuts are stored in `%APPDATA%\rpad`. To keep everything next to the executable (on a
USB stick, for example), create an empty file named `rpad.portable` beside
`rpad.exe`. No administrator rights or registry writes are needed. The
registry is only read, for the font list, theme and accent colour, unless
you turn on the Explorer integration.

If `settings.ini` is damaged, invalid values fall back to defaults. If the
data folder cannot be written, rpad still works and shows a notice.

## Linux

The Linux package is a `tar.gz` with the `rpad` binary. It runs on X11 and
Wayland, and needs glibc 2.34 or newer (Ubuntu 22.04, Debian 12, Fedora 35).

- **Libraries.** It loads the display libraries when it starts, and they are on
  any desktop: `libwayland-client` and `libxkbcommon` on Wayland, `libX11`,
  `libxcursor`, `libxkbcommon` and `libxkbcommon-x11` on X11. If X11 stops with
  an error naming `libxkbcommon-x11.so`, install `libxkbcommon-x11-0`.
- **Dialogs.** Open, Save, the folder, the font and the questions are drawn in the
  window, as on Windows. Only a question asked while the window is hidden (quitting from
  the tray with unsaved documents and crash recovery off) uses `zenity` or `kdialog`.
- **Menus.** They are drawn in the window, with the same items, access keys and
  shortcuts. Alt+letter or F10 opens them.
- **Fonts.** It uses DejaVu, Noto or Liberation, found under `/usr/share/fonts`,
  `/usr/local/share/fonts`, `~/.local/share/fonts` or `~/.fonts`. Font choice uses
  fontconfig (`fc-list`, `fc-match`). The toolbar shows text, as the icon font is
  a Windows one. Japanese and Chinese need Noto Sans CJK, WenQuanYi Zen Hei or Droid
  Sans Fallback.
- **Clipboard.** Copied text lives in rpad until a clipboard manager takes it, so
  it may be lost when rpad closes on a desktop without one.
- **Notification area.** `--tray` uses StatusNotifierItem, as on KDE, Xfce, Cinnamon
  and others. GNOME needs the AppIndicator extension. With no host for the icon,
  `--tray` is ignored and rpad opens as a normal window. On Wayland it cannot be
  hidden, so while resident the window is closed and made again; documents stay open.
- **Files.** New documents use LF. Saving follows symbolic links, and refuses a file
  you may not write even if you may write to its folder. Settings go in
  `~/.config/rpad`. The legacy fallback when opening a file is Windows-1252.
- **Theme and language.** "System" reads the GNOME settings when rpad starts, and
  does not follow later changes. The accent colour is the default one. The language
  comes from `LC_ALL`, `LC_MESSAGES` or `LANG`.
- **Differences.** Dropping files on the window works on X11, not on Wayland.
  *Show in File Manager* opens the folder with `xdg-open`.

Checked under WSL2 on X11: drawing, menus with keyboard and mouse, context menus,
copy, Save As and Open, a second launch that hands over its file, and resident mode.
`zenity` was replaced by a test script, so the real dialogs were not seen, and
`kdialog` was not run. The tray icon was checked against a simulated host. Wayland
was started, not used. A menu too long for the window scrolls, but this was not tried.

## Features

**Documents**
- Tabs with modified markers, middle-click to close and a context menu;
  the tab strip scrolls when there are many tabs.
- Drag a tab to move it (or Ctrl+Shift+PgUp / PgDn), and pin the ones you always want
  (right-click › Pin Tab): they stay at the start, keep with the session, and Close Others
  and Close All leave them open.
- New, Open (multi-select), Save, Save As, Save All, Close, Close Others,
  Close All, Reopen Closed Tab (Ctrl+Shift+T), Reload, Open Recent (with
  Clear), Copy Path, Reveal in Explorer.
- **Print** (File › Print, Ctrl+P, Windows): a Print dialog drawn in the window (the
  printer, the copies and the pages; Microsoft Print to PDF and the XPS writer ask
  where the file goes with the drawn Save dialog), then
  the document is drawn for paper on a thread of its own: syntax colours,
  line numbers if they are on, long lines wrapped, 10 pt fixed-width text on
  white paper, the file name and date on top and "Page n of N" below. Not on
  Linux yet.
- Closing the last tab either keeps an empty document or closes the window
  (Tools › Preferences).
- Unsaved-changes prompt (Save / Don't Save / Cancel) when closing a tab,
  and when exiting while crash recovery is off.
- **Crash recovery / hot exit** (on by default, can be turned off):
  unsaved text is written to recovery files 2 seconds after editing stops
  and on focus loss, and restored on the next start. Original files are never
  touched by recovery.
- Session restore (open tabs, caret, scroll position, bookmarks).
- **Local history** (off by default): a copy of the previous version is
  kept before each save; File › Local History opens old versions read-only.
- Optional autosave when the window loses focus (off by default).
- Atomic save: a temporary file plus `ReplaceFileW`, falling back to an
  in-place write when the folder does not allow a temporary file.
- Detects files changed or deleted by other programs (when the window gets
  focus), offers Reload / Keep my version, and asks before overwriting a
  newer file on disk. With Tools › Preferences › Reload Files Changed by Other
  Programs (off by default), documents without unsaved changes take the new text
  by themselves, checked every 2 seconds; those with unsaved changes still ask.
- **Follow File** (File › Follow File): for logs. What another program adds to the
  file shows within a second, and the view stays at the end while the caret is
  there. The document cannot be edited meanwhile, and a log started again from
  nothing is read again. Files over 256 MB are not followed.
- Read-only files open read-only; files with binary content (NUL bytes)
  open view-only so they cannot be damaged. Save As works for both.

**Encodings and line endings**
- UTF-8, UTF-8 with BOM, UTF-16 LE/BE (with or without BOM), plus 22 legacy
  code pages (Windows-125x, ISO-8859-x, KOI8, IBM866, Shift_JIS, EUC-JP,
  GBK, Big5, EUC-KR).
- Detection: BOM → UTF-16 heuristics → valid UTF-8 → the system code page.
  Reopen with a different encoding at any time.
- Text is never silently corrupted. If bytes cannot be decoded, the
  document says so and asks before saving replacement characters. Saving
  to an encoding that cannot represent a character is refused, with the
  line and column of the first such character, and the file is left
  unchanged.
- CRLF / LF / CR are detected and preserved; mixed line endings are
  reported. Convert from the Format menu or the status bar.

**Editing**
- Undo/redo with typing coalesced into words; every tool and replace is
  one undo step.
- Multiple carets: Ctrl+click, Alt+drag column selection, Ctrl+Alt+Up/Down,
  add next occurrence (Ctrl+Alt+D), select all occurrences (Ctrl+Shift+L),
  split selection into lines.
- Duplicate, delete, move and join lines; indent/outdent; toggle comment;
  auto-indent with bracket-aware indentation; smart Home; overwrite mode.
- Tabs or spaces, tab width 2/4/8, and converting indentation either way.
- Each document keeps its own indentation: what `.editorconfig` says
  (`indent_style`, `indent_size`, `tab_width`; its other properties are not used), or
  else what the text already uses; makefiles and Go use tabs. Choosing another one in the status
  bar changes only that document; where nothing was detected it changes the default. Format ›
  Indentation › Detect from Each File turns this off.
- Brackets and quotes close themselves; typing the closer steps over it, Backspace
  takes both, and with text selected they wrap it. Quotes only where the language uses
  them for strings, so apostrophes in prose stay single (Format › Close Brackets and Quotes).
- **Bookmarks** (Search › Bookmarks, or Ctrl+click on the line number): they move with their
  lines, show on the scrollbar and are kept with the session. Bookmark every line with a
  match, and copy, cut or delete the bookmarked lines, or delete all the others.
- The other occurrences of the word at the caret, or of the selected text, are
  highlighted (View › Highlight Occurrences of the Word).
- Changed lines are marked beside the text: orange while they differ from the file, green once
  saved, if they changed since the file was opened. A tick shows where lines were removed
  (View › Mark Changed Lines).
- Word completion: Ctrl+Space lists the words of the document that start like the one at the
  caret, the nearest first, and those of the language. In code the list also comes up after
  three letters (Format › Suggest Words While Typing): Tab takes the word, or the arrows and Enter.
- **Two views** (View › 2 Views, Ctrl+\): side by side or one over the other, of the same document
  or of two. Each keeps its place and its selection, F6 or a click goes to the other, and the bar
  between them can be dragged. The tab chosen opens in the view in use. The division is not kept
  with the session.
- Indentation guides: a faint line at each level, in code (Format › Indentation › Indentation Guides).
- Line numbers, current-line highlight, whitespace and EOL markers, control
  characters drawn as symbols, word wrap, long-line ruler, zoom
  (Ctrl+wheel), font chooser, full screen.
- Wide CJK characters and emoji take two columns; combining marks attach
  to the previous character.

**Search**
- Find and replace bar: match case, whole word, regular expression, in
  selection, wrap-around, live match count ("3 of 12"), highlighted
  matches with markers on the scrollbar, and find/replace history.
- Replace All shows a preview (count, lines, first changes) and asks to
  confirm. Regex replacements support `$1` / `${name}` and `\n`, `\t`.
- Find in open documents, and find in files (folder, filter such as
  `*.rs;*.txt`; skips binary files, files over 32 MB and `.git` / `target`
  / `node_modules` style folders; runs in the background and can be
  stopped). Results are listed in a panel; Enter or a click jumps there.
- Show only the lines that match (Alt+M in the find bar, or Search › Show Only Matching Lines),
  with their real line numbers. They can be edited; closing the find bar shows every line again.
- Replace in files (Ctrl+Shift+H): it searches first, shows what was found and asks. Files open in
  rpad change in their tabs, where you can undo and save; the others change on disk, after
  a copy of each goes to its local history. Encoding and line endings are kept, and a file
  where they are not certain is left alone and listed first.
- Go to line (`line` or `line:column`, previews while typing), go to
  matching bracket (Ctrl+B), go to symbol, and an outline panel.
- Regular expressions use the `regex` crate (linear time, no catastrophic
  backtracking) with size limits.

**Syntax**
- Highlighting for Rust, C, C++, C#, Java, JavaScript, TypeScript, Go,
  Python, PHP, Ruby, Lua, Kotlin, Swift, CMake, makefiles, HTML, CSS, JSON, XML, Markdown,
  SQL, Shell, PowerShell, Batch,
  INI, TOML, YAML, Properties, Diff, Log, reStructuredText, AsciiDoc, LaTeX,
  subtitles, iCalendar/vCard, RTF and CSV. The language is detected from the
  extension and the first line (shebang, `<?xml`), and can be overridden
  from the status bar. Unknown files are plain text.
- Code folding (braces, tags, indentation, Markdown headings) and matching
  bracket highlight.
- Web and mail links (`http://`, `https://`, `mailto:`, `www.`) are underlined;
  a double click opens one in the browser (Ctrl+click still adds a cursor).

**Text tools** (Tools menu; selection or the whole document; all undoable)
- Case: UPPER, lower, Title, Sentence, iNVERT.
- Lines: sort ascending/descending/case-insensitive/natural, reverse,
  remove duplicates, remove blank lines, trim trailing/leading whitespace,
  add prefix/suffix. Align Columns lines up what comes between commas, `=`, `|` or any other text
  (or between the spaces), leaving alone what is in double quotes.
- Whitespace: tabs → spaces, leading spaces → tabs.
- Encode/decode: JSON string, XML entities, URL percent-encoding, Base64.
- JSON: format (indented as the document is) or minify the selection or the whole document. Numbers,
  strings and comments stay as written, several values in a row (JSON Lines) too, and what is not
  JSON is refused with its line and column.
- Insert GUID (Edit menu), one per caret, and Copy SHA-256 of the selection (as UTF-8) or of the
  document as it would be saved.
- Changes to many lines of the whole document ask first.

**Markdown and XML**
- Markdown preview pane (off by default, Ctrl+Shift+M), rendered offline.
  Links are shown but never opened; images are shown as their alt text and
  nothing is fetched.
- XML: well-formedness check with line and column of the first error;
  Format XML re-indents element-only content and keeps text, CDATA,
  comments and `xml:space="preserve"` exactly as they are. It refuses to
  touch documents that are not well-formed.

**Other**
- Command palette (Ctrl+Shift+P) with fuzzy search over every command.
- **Macros** (Tools › Macros): Ctrl+Shift+R starts and ends the recording of what you type and the
  commands you run, not of the mouse; F8 plays it, once, a number of times or until the end of the
  document, as one undo step per document. Nothing is asked while it plays: a step that would ask, an error, or a
  search that finds nothing (or starts over, when played several times) ends it. Macros can be saved
  by name in `macros.txt`, a step per line, and run from the command palette or with keys of their own.
- **Keyboard shortcuts** can be changed: Tools › Edit Keyboard Shortcuts opens `shortcuts.txt`, which
  lists every command. A line such as `Ctrl+K = DeleteLine` gives a command those keys, and
  `Ctrl+D =` takes them away. It counts as soon as the file is saved in rpad, and lines that cannot
  be used are told.
- Snippets: insert from a list, save the selection as a snippet, or edit
  `snippets.txt`.
- Light, dark or system theme (follows Windows), the system accent colour,
  and per-monitor DPI. In the dark theme the menu bar, its menus, the
  context menus and the tray menu are dark too.
- Ten interface languages (see above), switchable at run time.
- **Toolbar** (View › Toolbar, shown by default): quick buttons for New, Open, Save,
  Save All, Close, Print, Undo, Redo, Cut, Copy, Paste, Outdent, Indent, Toggle
  Comment, Find, Replace, Go to Line and Zoom, and toggles (shown pressed while on) for
  Word Wrap, whitespace, line numbers, the outline panel and the Markdown preview.
  Buttons that do not fit a narrow window are left out.
- Native menus with shortcuts and mnemonics, tooltips on toolbar and
  status-bar items, and a status bar showing position, selection, line
  count, insert/overwrite mode, zoom, indentation, encoding, line ending
  and language. Clicking a status item changes it.
- Screen readers: the window exposes its controls (tabs, buttons, fields,
  lists and the editor's current line) through UI Automation via AccessKit.

## Keyboard shortcuts

These are the built-in ones; `shortcuts.txt` changes them.

| Action | Shortcut |
| --- | --- |
| New / Open / Save / Save As | Ctrl+N / Ctrl+O / Ctrl+S / Ctrl+Shift+S |
| Save All | Ctrl+Alt+S |
| Print (Windows) | Ctrl+P |
| Close tab | Ctrl+W, Ctrl+F4 |
| Reopen closed tab | Ctrl+Shift+T |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab, Ctrl+PgDn / Ctrl+PgUp |
| Undo / Redo | Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z |
| Cut / Copy / Paste | Ctrl+X / Ctrl+C / Ctrl+V (Shift+Del, Ctrl+Ins, Shift+Ins) |
| Select all | Ctrl+A |
| Duplicate line or selection | Ctrl+D |
| Delete line | Ctrl+Shift+K |
| Move line up / down | Alt+Up / Alt+Down (Ctrl+Shift+Up / Down) |
| Join lines | Ctrl+J |
| Indent / outdent | Tab / Shift+Tab, Ctrl+] / Ctrl+[ |
| Toggle comment | Ctrl+/ |
| Caret above / below | Ctrl+Alt+Up / Ctrl+Alt+Down |
| Add next occurrence / select all occurrences | Ctrl+Alt+D / Ctrl+Shift+L |
| Split selection into lines | Alt+Shift+I |
| Column selection | Alt+drag |
| Add caret | Ctrl+click |
| Insert date/time | F5 |
| Insert snippet | Ctrl+Shift+J |
| Overwrite mode | Insert |
| Find / Replace | Ctrl+F / Ctrl+H |
| Find next / previous | F3 / Shift+F3 (Enter / Shift+Enter in the find box) |
| Find options (in the find bar) | Alt+C case, Alt+W word, Alt+R regex, Alt+L in selection, Alt+M only matching lines |
| Replace all (in the find bar) | Alt+A, Ctrl+Alt+Enter |
| Find / replace in files | Ctrl+Shift+F / Ctrl+Shift+H |
| Complete word | Ctrl+Space |
| Move tab left / right | Ctrl+Shift+PgUp / Ctrl+Shift+PgDn |
| Go to line / bracket / symbol | Ctrl+G / Ctrl+B / Ctrl+Shift+O |
| Toggle / next / previous bookmark | Ctrl+F2 / F2 / Shift+F2, Ctrl+click on the line number |
| Word wrap | Alt+Z |
| Fold / unfold current | Ctrl+Shift+[ / Ctrl+Shift+] |
| Fold all / unfold all | Alt+0 / Alt+Shift+0 |
| Zoom in / out / reset | Ctrl+= / Ctrl+- / Ctrl+0, Ctrl+wheel |
| Markdown preview | Ctrl+Shift+M |
| Two views side by side / go to the other view | Ctrl+\ / F6 |
| Record / play macro | Ctrl+Shift+R / F8 |
| Full screen | F11 |
| Command palette | Ctrl+Shift+P |
| UPPERCASE / lowercase | Ctrl+Shift+U / Ctrl+U |
| Keyboard shortcuts list | F1 |

## Architecture

| Module | Contents |
| --- | --- |
| `doc` | Rope buffer (`ropey`), multi-selection, transactional undo/redo, editing operations |
| `io` | Encoding detection, decoding and strict encoding; file load and atomic save |
| `syntax` | Folding and outline (language definitions and the per-line incremental lexer are in `rt-syntax`) |
| `search` | Find/replace planning, find and replace in files |
| `tools` | Text transformations, the JSON formatter and the XML checker/formatter |
| `app` | Application state, commands, documents, session, recovery, settings, input handling |
| `ui` | Widgets, the editor view, Markdown preview (CPU drawing with system fonts is in `rt-gfx`) |
| `i18n` | Interface languages: the translation table (`strings.txt`), lookup with fallbacks |
| `win` | Win32 integration from `rt-sys`: menus (with dark mode), common dialogs, clipboard, tray icon, single-instance hand-off |
| `linux` | Linux integration from `rt-sys`: clipboard, dialogs through zenity or kdialog, fonts, tray icon, single-instance hand-off |

The application logic talks to the OS through a small `Host` trait (dialogs
and clipboard). This lets the workflow tests drive the whole app without a
window. `unsafe` is limited to Win32 calls: the `rt-sys` crate, plus single
calls for `ReplaceFileW` (atomic save), `GetACP` (system code page) and the
cursor position. Each one has a `SAFETY` comment.

Translations live in `src/i18n/strings.txt`: one line per string, keyed by
its US English text, with tab-separated columns per language. Menu labels
carry their own `&` access key; Japanese and Chinese use the Windows
convention `ファイル(&F)`. Empty en-GB or pt-PT cells fall back to en-US or
pt-BR.

Dark menus use the same undocumented techniques as other Win32 editors:
uxtheme's preferred-app-mode functions for popup menus, and the
`WM_UAHDRAWMENU`/`WM_UAHDRAWMENUITEM` messages to paint the menu bar
(`crates/rt-sys/src/win/darkmode.rs`). The functions are looked up at run time, so on
Windows versions without them the menus just stay light.

## Tests

`cargo test -p rpad` runs 161 tests on Windows and 159 on Linux. They cover the buffer and editing operations,
encodings (round trips, detection, unmappable characters), line endings,
folding, search, text tools, XML, settings, session and recovery files, and
end-to-end workflows through a mock host (the lexer, layout and menus are
tested in the shared crates):

- byte-exact round trips for UTF-8, UTF-8 BOM, UTF-16 LE/BE, CR/LF/CRLF
  and Windows-1252;
- refusing to save unmappable characters, and leaving the file untouched;
- prompts on close (Cancel / Save with cancelled dialog / Save / Don't
  Save), and closing the last tab;
- external change and deletion detection, and confirming before
  overwriting a newer file;
- automatic reload, following a log, `file:line` arguments, indentation per document and
  `.editorconfig`, bookmarks, changed lines, only matching lines, pinned and moved tabs,
  word completion, replace in files, macros, changed shortcuts, two views, JSON, and brackets and quotes that close themselves;
- replace all with preview and a single undo, regex groups, invalid regex;
- crash recovery round trip, recovery disabled, session restore, and local
  history;
- text tools and their undo, line operations, multi-caret typing, the
  clipboard and the command palette;
- a 16+ MB file opening in large-file mode;
- translations: every row has all languages, matching `{}` placeholders,
  line breaks and exactly one menu access key; within each menu (the
  editor and tab context menus included) no two items share an access key
  in any language; every string the code
  translates (`tr`, `tf`, notices, tool names, every command, menu and
  palette label) has a row; and the whole window is rendered in German
  with all panels open while recording any lookup without a translation.

## Verified manually (Windows 10, 100 % scaling)

Release build: no warnings, clippy clean, all tests passing.
`dumpbin /dependents` shows only system DLLs (no VC runtime).

In the running app:
- tabs, Rust and Markdown highlighting, folding markers, the status bar;
- the find/replace bar with live count and scrollbar markers;
- Alt+A → Replace All preview dialog → replaced and marked modified;
- the command palette, Markdown preview, outline panel, toolbar, light and
  dark themes;
- recovery after the process was force-killed (unsaved edits restored);
- the single-instance hand-off;
- a 106 MB / 1,000,001-line log opening in about 0.5 s using about 145 MB
  of RAM, with instant Ctrl+End and Go to line and a background count of
  1,000,000 matches;
- switching the language at run time (German) and starting in Japanese:
  menu bar, menus, find bar, status bar, tabs and notices are translated,
  and CJK text renders in the window and the menus;
- dark menu bar and dark File/Edit/Format menus, context menu and tray
  menu in the dark theme;
- `--tray`: starts hidden (about 20 MB), a second launch shows the window,
  Alt+F4 hides it with unsaved edits kept, launching with a file shows it
  and opens the file, and tray menu › Exit quits (hot exit with recovery).

Not exercised by hand (code paths exist; some are covered by unit tests):
IME composition with a real Asian input method, screen-reader use, every
language other than German and Japanese on screen (they share the same
code and table checks), restarting Explorer while resident (the icon is
re-added on `TaskbarCreated`), high-DPI
monitors and DPI changes, drag-and-drop from Explorer, find in files in the
UI (its search engine is unit-tested), snippets and local history dialogs
in the UI, and fonts other than the default.

## Limitations

- Windows and Linux only: see [Linux](#linux) for what differs there.
- Files over 256 MB are refused. Files over 16 MB open in large-file mode:
  syntax highlighting, folding, the outline and word wrap are off.
- Text is drawn on a monospace cell grid without complex text shaping:
  right-to-left scripts (Arabic, Hebrew) and scripts that need shaping
  (Devanagari, Thai) display as separate glyphs in logical order, emoji are
  monochrome, and there are no ligatures.
- Highlighting uses a per-line lexer per language, not a full parser, so
  rare constructs may be coloured incorrectly. Folding is based on
  brackets, tags, indentation or headings.
- Match highlighting in the editor is capped for very large match counts;
  the count itself is exact.
- Regular expressions match within the document text but do not support
  look-around or backreferences (a limitation of the linear-time engine).
- Undo history is not kept across restarts, although unsaved text is.
- No spell checking or plugins. Macros do not record the mouse, and the division in two views is
  not kept across restarts.
- The questions and the Open, Save, folder, font and Print dialogs are drawn by rpad,
  in its theme and language. Windows' own are used only while the window is hidden
  (quitting from the tray with unsaved documents and crash recovery off). The Print
  dialog has no printer settings (paper, orientation, quality): those come from the
  printer's defaults in Windows.
- Keyboard shortcut names (Ctrl, Shift…) are shown in English in menus in
  every language. The command-line help (`--help`) is in English.
- The translations were written for this project; corrections from native
  speakers are welcome in `src/i18n/strings.txt`.

## License

MIT. See [LICENSE](../../LICENSE).
