# rkeys

A portable key macro tool for Windows, written in Rust. Each program has its
own macros: a special key types a sequence of text and keys into the program
in front, such as F10 in rpad typing `CTRL+H amanha TAB amanhã ENTER`.

[Versão portuguesa](README.pt.md)

rkeys is part of [rust-tools](../../README.md). Commands below run from the
repository root.

`rkeys.exe` is a single 1.9 MB executable: no installer, no runtime, no DLLs
beyond those that ship with Windows. It makes no network connections and has
no telemetry (only **Help › Check for Updates…**, when you choose it). It runs
on Windows only.

## Use

```text
rkeys [--tray] [--new-window] [--admin]
```

1. **File › Add Program…** (Ctrl+O) lists the programs running; choose one.
   A program is known by its path, and by its name when it was moved.
2. **File › New Macro** (Ctrl+N) adds a macro to the program selected. Choose
   its key and when it works:
   - **Maximized or not**: whatever the window's state;
   - **Maximized only**: only with the program's window maximized;
   - **Not maximized only**: only with it not maximized.

   A minimized window never receives a macro.
3. Write the sequence (Enter or F2 edits it, Esc stops).

While rkeys runs (in the window or resident), pressing the key in that
program types the sequence. In other programs the key does what it always
does. **File › Pause Macros** (Ctrl+P) turns all the macros off for a while.

### The keys

F1–F12, Print Screen, Scroll Lock, Pause, Insert, Home, Page Up, Delete, End,
Page Down, Backspace, Tab, Caps Lock, Enter, Num Lock, Esc, and the
modifiers: left and right Shift, left and right Ctrl, Windows, left Alt and
Alt Gr.

- A normal key that has a macro in the program in front is swallowed: the
  program does not see it. Held down, the macro is typed again as the key
  repeats.
- A modifier fires when it is **tapped alone**: pressed and released within a
  second, with no other key or mouse click in between. Ctrl+C, Shift+click and
  Alt+Tab work as always. After a tapped Alt, Alt Gr or Windows key rkeys sends
  a harmless key, so that the menu bar or the Start menu does not open.
- The **Fn** key of laptops is handled by the keyboard itself and never
  reaches Windows, so no program can use it.

### Sequences

```text
CTRL+H amanha TAB amanhã ENTER
```

- Key names in capitals are keys: `ENTER`, `TAB`, `ESC`, `SPACE`,
  `BACKSPACE`, `DELETE`, `INSERT`, `HOME`, `END`, `PGUP`, `PGDN`, `UP`,
  `DOWN`, `LEFT`, `RIGHT`, `F1`–`F24`, `CAPSLOCK`, `NUMLOCK`, `SCROLLLOCK`,
  `PRTSCN`, `PAUSE`, `MENU`.
- Combinations join keys with `+`: `CTRL+H`, `CTRL+SHIFT+S`, `ALT+F4`,
  `WIN+D` (the modifiers and the key after them in any case).
- Anything else is text, typed as it is, whatever the keyboard layout: words
  in a row keep the spaces between them. Characters the keyboard has a key
  for are typed with that key (and Shift), as a person would, because many
  programs and games read keys only; the others (those of Alt Gr, accents
  typed with a dead key, other alphabets) are sent as Unicode characters.
- Text in double quotes is exact: `"TAB"` types the word, `" olá "` keeps its
  spaces; `\"` and `\\` inside quotes are a quote and a backslash.
- `WAIT 300` waits 300 ms (up to 60000).
- `<phrases 1>` types the next line of the list `phrases 1`: each time the
  key is pressed, the line after the last one (back to the first after the
  end). `<?phrases 1>` types a line at random, never the same twice in a row.
  Example: `CTRL+F <phrases 1> ENTER`.

### Lists

A list is a text file with one item (a word or a phrase) per line, named
after the list (`phrases 1.txt`), in the `lists` folder next to the macros;
**File › Open Lists Folder** opens it. Blank lines are left out. The same
list serves every program. The file is read each time a macro starts, so a
change counts at once. Where each list is goes in `lists.txt`, so the next
line follows even after rkeys starts again. A macro that names a list that is
missing or empty types nothing, and says so in the status bar; the editor
warns about it too.

**Help › How to Write Sequences** (F1) shows this in the window.
**View › Slower Steps** and **Faster Steps** set the pause between steps
(20 ms by default). If another window comes to the front while a macro is
being typed, rkeys stops.

**Administrator:** Windows does not let a program send keys to one running as
administrator. Such programs are shown locked; **File › Restart as
Administrator** (or `rkeys --admin`) opens rkeys again elevated, keeping the
desktop user's macros and settings.

**Resident mode:** `rkeys --tray` starts hidden in the notification area,
where the macros keep working. Launching rkeys again or clicking the tray icon
shows the window; closing the window only hides it. The tray icon's menu
pauses and resumes the macros, and quits. **File › Start with Windows**
starts it this way with the session.

The macros are kept in `macros.txt` and the settings in `settings.ini`, in
`%APPDATA%\rkeys`, or next to the program when a file named `rkeys.portable`
exists there.

## Keyboard

| Keys | Does |
| --- | --- |
| Ctrl+O | Add a program |
| Ctrl+N | New macro |
| Ctrl+P | Pause the macros |
| Ctrl+Shift+Del | Delete the macro |
| F1 | How to write sequences |
| ↑ ↓ | Another macro |
| PgUp PgDn | Another program |
| Enter, F2 | Edit the sequence |
| Esc | Stop editing |

## Build

```powershell
./dev.ps1 build --profile release-small -p rkeys
./dev.ps1 test -p rkeys
```

## Languages

English, British English, German, Spanish, French, Italian, Japanese,
Brazilian and European Portuguese, Simplified Chinese (**View › Display
Language**).

## License

MIT.
