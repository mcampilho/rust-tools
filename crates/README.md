# Shared crates

[Versão portuguesa](README.pt.md)

The code that rcalc, rpad, rview, rsize, rdup, rwall, rpack, rinst, rclean and rpause have in common. A new tool of the same kind
(a single executable that draws its own interface on the CPU) starts from these
crates and only writes what is its own.

| Crate | What it gives | Depends on |
| --- | --- | --- |
| `rt-cli` | What the command-line apps (`*-cli`) share: the texts of an app in English, Portuguese and Spanish with the language chosen from an environment variable or the system (`Texts`, `language`), a check for the table (`table_problems`), and sizes as `du -h` writes them (`human`) | rt-sys |
| `rt-core` | Ten UI languages (`i18n`), settings in a `key=value` file with portable mode (`store`), the menu tree (`menu`), a small JSON reader (`json`), a line of text being edited: caret, selection, words, paste (`textedit`), names in order with their numbers by value (`natural`) | nothing |
| `rt-lizard` | LZ5 and Lizard compression for rpack: the frames, over the original C block compressors (`c/`, BSD 2-Clause) | twox-hash, cc |
| `rt-dups` | Finding duplicate files and folders: the search (`search`: reading with `rt-scan`, then size, the first and last bytes and BLAKE3 of the whole contents), the cache of hashes (`cache`), folders that are copies of one another (`folders`), the filters and the reading of the text of their boxes (`filter`), and folders for tests (`testing`) | rt-core, rt-scan, blake3, windows-sys |
| `rt-clean` | What the cleaner cleans, without a window: the targets (temporary files, caches, shortcuts, registry entries), measuring and removing them (`targets`, `clean`, `managers`, `registry`, `shortcuts`), and what the privileged service keeps of it (`snapshot`) | rt-core, rt-sys, rt-svc |
| `rt-inst` | The programs installed (`inventory`: the registry, `msi`, `appx`, dpkg and rpm in `linux_pkgs`), and the inventory as a snapshot of the privileged service (`snapshot`) | rt-sys, rt-scan, rt-svc |
| `rt-svc` | The privileged service (see [docs/service.md](../docs/service.md)): the protocol (`codec`, `frame`, `proto`), the named pipe, the levels of a client from its token, the check of the folder the service runs from, and the client the tools use (`client`). On other systems the client finds no service | windows-sys |
| `rt-gfx` | Drawing with tiny-skia and text with ab_glyph (`gfx`), monospace text layout (`layout`), menus drawn in the window (`menu`), a message panel and text cut with an ellipsis (`dialog`) | rt-core, tiny-skia, ab_glyph |
| `rt-sys` | Clipboard, theme, language, links, local time, the Recycle Bin or trash, Windows shortcuts read without COM (`lnk`), registry keys and values saved to a `.reg` file then deleted (`regfile`), the user's folders and the drives (`places`), the font families installed and their files (`fonts`); on Windows: the printers and print jobs (`print`), main window messages, single instance, administrator rights, native and dark menus, dialogs, tray icon with a menu of the app's own (`tray::popup`), the console a program was started from (`print_to_console`), Explorer integration for the current user (`assoc`: file types and folders), what file types are called (`file_type_name`), reading the registry in either view and loading a user's hive (`reg`), the icons of programs (`icon`), the user's SID (`user_sid`); on both, the processes running (`procs`: list, command line and folder, close, end, suspend, resume, start again with the same parent, so with its rights, never more; `company` from the version information; whose a process is, by the desktop's user even when elevated with another account, `other_account`; used by rpause and rscoop-cli's `update --restart`); on Windows, the services (`services`: list with their process and command line, the running ones that need one, stop, pause, resume and start, waiting for each; used by rpause); on Windows, the keyboard (`keys`: a low-level keyboard and mouse hook on a thread of its own that can swallow keys, keys and text sent with `SendInput` and marked as the app's own, the window in front with its state, the key of a character in that window's layout; used by rkeys); on Linux: zenity/kdialog dialogs, single instance over a Unix socket, StatusNotifierItem icon (with a menu of the app's own: `Shell::with_items`) | rt-core, windows-sys / arboard, ksni, libc |
| `rt-ops` | Deleting for good and moving to another drive on several threads, as many as the drive takes well (`media`), with progress and a way to stop; links are never followed. `guard`: the folders of the system and of the users, which rsize refuses to delete | windows-sys / libc |
| `rt-scan` | Reading a folder tree the fastest way there is: the Everything index, the NTFS table read directly, or folder by folder (`scan_with`), taking what did not change from the last reading (`keep_readings`, `journal`, `reading`); the compact tree it is read into (`model`), the drives and the space of a folder's volume (`volumes`), sizes and dates as shown (`format`) | rt-core, rt-sys, windows-sys / libc |
| `rt-scoop` | A Scoop installation read as Scoop reads it: roots and configuration (`install`), manifests and the architecture rules (`manifest`), `Compare-Version` (`version`), buckets (`buckets`), installed apps and their state (`apps`), from a query to a manifest and its dependencies (`resolve`); and what an installed app puts around itself: shims (`shims`), `current`, `persist` and modules (`links`), environment variables (`env`), Start menu shortcuts (`shortcuts`), the registry and processes (`system`), the scripts of manifests run by Scoop's own code (`hooks`) | rt-core, rt-sys |
| `rt-ui` | The window shell: making the window and its surface (`window`), the title bar and menu theme, keyboard and mouse of the drawn menus (`menus`), the message panel for About, shortcuts and help, and questions with two buttons or more (`Message`), the Open, Save and folder dialogs (`files`), the font chooser (`font`), the Print dialog (`printing`, Windows), resident mode on Linux (`resident`), the Explorer menu of folders (`explorer`), the controls of settings pages: buttons, check boxes, text boxes, steppers (`controls`), and the toolbar of quick buttons under the menus (`toolbar`: the app gives its commands, glyphs and names; the glyph over its name or alone) | rt-core, rt-gfx, rt-sys, winit, softbuffer |
| `rt-syntax` | Language definitions and a line-at-a-time lexer for syntax highlighting | nothing |
| `rt-build` | `build.rs` helper: icon, version and manifest in the Windows executable | tiny-skia |

Linux builds always include both X11 and Wayland: the same executable runs on
either.

## What stays in each app

- Its `Shell` and event loop (`main.rs`): what each command does, its own
  keys and mouse. The window is made with `rt_ui::window`.
- Its screens, its theme colours and its icon (`ui/appicon.rs`). Settings
  pages use `rt_ui::controls` (rwall); rcalc and rpad keep their own controls,
  with keyboard focus and screen-reader nodes.
- Its translation table (`src/i18n/strings.txt`). Strings used by the crates
  (dialog buttons, settings errors) are in `rt-core/src/strings.txt`, looked up
  after the app's table.
- Small modules that give the crates the app's identity: name, settings file,
  file types, `WM_COPYDATA` tag.

## Starting a new tool

1. Create `apps/<name>/` with a `Cargo.toml` that depends on the crates it needs
   (paths `../../crates/rt-*`), plus winit, softbuffer and tiny-skia, with the
   Linux features of the other apps (`x11`, `wayland`, ...). rcalc is the
   smallest example; rsize the newest, with menus and no resident mode.
2. `build.rs`: include `src/ui/appicon.rs` and call
   `rt_build::windows_resources(&rt_build::Resources { name, description, icon, icon_source, manifest })`.
3. Translations: a `Catalog` over `strings.txt`, installed before the first lookup:

   ```rust
   static TABLE: rt_core::i18n::Catalog = rt_core::i18n::Catalog::new(include_str!("strings.txt"), '\t');
   rt_core::i18n::install(&TABLE);
   rt_core::i18n::set_lang(rt_sys::system_lang());
   ```

   `rt_core::i18n::check_table` and `record_misses` help write the tests that
   keep every string translated.
4. Settings: `rt_core::store::Location::detect(Place { app, file, file_marks_portable })`.
5. Window and drawing: `rt_ui::window::create(el, attrs, name)` gives the window
   and its surface (`icon`, `theme`, `apply_theme`, `remember_size` too). Draw
   each frame into an `rt_gfx::Gfx` and show it with `rt_ui::window::present`.
   Controls: `rt_ui::controls::Painter` with the app's own click type, and
   `Palette::new(dark, accent)`.
6. Menus: describe them once as `rt_core::menu::Tree<Command>` and implement
   `MenuCommand` for the command type. On Windows, `rt_sys::win::menu::MenuBar`
   shows them natively (`rt_ui::window::menu_theme` for dark mode); on Linux,
   `rt_gfx::menu::Menu` draws them and `rt_ui::menus` turns keys and clicks into
   a `Step` (open a menu, run a command, draw again). rsize's `menu_step` is
   the model.
7. Messages: `rt_ui::Message::new(title, text)` for About, Keyboard shortcuts
   and `--help` without a console.
8. System: `rt_sys::win::subclass` on the main window (Windows) or
   `rt_ui::resident::start` (Linux) for single instance and the tray icon;
   `rt_ui::explorer` for an "Open with" verb on folders.

`./dev.ps1 test --workspace` also runs the crates' own tests.
