//! A file browser drawn in the window, in its theme (Windows' own Open, Save
//! and folder dialogs only follow the system's theme, and not a window set to
//! dark or light by itself): open one or several files, save one, or choose
//! a folder.
//!
//! [`FileDialog`] is drawn over the window like a message panel; the window
//! passes it the pointer and the keys while it shows, and it says when the
//! user chose or cancelled ([`Outcome`]). The user's folders and the drives
//! are on the left ([`rt_sys::places`]), the folder's contents on the right
//! (folders first; sorted by a click on a column's header), the path at the
//! top (a click makes it a text box: type a path and Enter) and the name at
//! the bottom.

use crate::controls::{Painter, Palette};
use rt_core::i18n::{tf, tr};
use rt_core::textedit::TextEdit;
use rt_gfx::dialog::{ellipsize, ellipsize_middle, DialogStyle};
use rt_gfx::{Align, Color, FontId, Gfx, Rect};
use rt_sys::places::{Kind, Place};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use winit::keyboard::{Key, NamedKey};

/// What the dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One file, or several (`multi`: Ctrl and Shift with a click).
    Open {
        multi: bool,
    },
    Save,
    /// A folder: the one selected, or the one shown.
    Folder,
}

/// A kind of file the list shows: its name ("CSV files") and patterns
/// (`*.csv`); `*` or `*.*` is every file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub patterns: Vec<String>,
}

impl Filter {
    /// `patterns` separated by `;` (`*.png;*.jpg`).
    pub fn new(name: &str, patterns: &str) -> Filter {
        Filter {
            name: name.to_string(),
            patterns: patterns.split(';').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect(),
        }
    }

    /// Every file.
    pub fn all() -> Filter {
        Filter::new(tr("All files"), "*")
    }

    fn takes(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.patterns.is_empty() || self.patterns.iter().any(|p| p == "*" || p == "*.*" || wildcard(p, &name))
    }

    /// The extension a saved name gets when it has none: that of the only
    /// pattern, if it is `*.ext`.
    fn extension(&self) -> Option<&str> {
        match self.patterns.as_slice() {
            [p] => p.strip_prefix("*.").filter(|e| !e.is_empty() && !e.contains(['*', '?'])),
            _ => None,
        }
    }
}

/// `*` and `?` over the whole of `name` (both in lower case).
fn wildcard(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < n.len() {
        if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// What the user did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed.
    Nothing,
    /// Draw again.
    Redraw,
    /// The files (Open), the file (Save) or the folder chosen.
    Chosen(Vec<PathBuf>),
    Cancelled,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Col {
    Name,
    Date,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    List,
    Name,
    Path,
}

/// Where a click lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Up,
    Path,
    Place(usize),
    Header(Col),
    Row(usize),
    List,
    Name,
    Filter,
    Primary,
    Cancel,
    Track,
    Thumb,
}

/// The folder the last dialog ended in: where the next one starts.
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

pub struct FileDialog {
    mode: Mode,
    title: String,
    filters: Vec<Filter>,
    filter: usize,
    dir: PathBuf,
    entries: Vec<Entry>,
    /// Selected rows; `cursor` is the one the keys move, `anchor` where Shift starts.
    sel: Vec<usize>,
    cursor: Option<usize>,
    anchor: Option<usize>,
    /// The first row shown.
    top: usize,
    name: TextEdit,
    path: TextEdit,
    focus: Focus,
    places: Vec<Place>,
    sort: (Col, bool),
    /// Shown under the list until the next action: why something failed.
    error: Option<String>,
    /// The file Save would replace, waiting for the user's answer.
    replace: Option<(PathBuf, crate::message::Message)>,
    hot: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    /// Rows that fit, and the geometry of the list and the text boxes, from the last drawing.
    rows_shown: usize,
    list: Rect,
    track: Rect,
    name_box: Rect,
    path_box: Rect,
    name_at: Vec<(usize, f32)>,
    path_at: Vec<(usize, f32)>,
    /// Dragging the scroll bar: the pointer's y and `top` when it started.
    drag: Option<(f32, usize)>,
    last_click: Option<(Instant, usize)>,
    /// Typed in the list: the start of a name to go to.
    typed: (String, Option<Instant>),
    /// The pointer's x in a text box being dragged, to select.
    selecting: bool,
    /// Where the pointer is (for `window_event`).
    pointer: (f32, f32),
}

impl FileDialog {
    /// A dialog titled `title`, showing `dir` (or where the last one ended,
    /// or Documents), listing what `filters` take (the first one at first;
    /// none means every file). `name`: the name a Save starts with.
    pub fn new(mode: Mode, title: &str, dir: Option<&Path>, filters: Vec<Filter>, name: &str) -> FileDialog {
        let places = rt_sys::places::places();
        let start = dir
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| LAST.lock().ok().and_then(|l| l.clone()).filter(|d| d.is_dir()))
            .or_else(|| places.iter().find(|p| p.kind == Kind::Documents).map(|p| p.path.clone()))
            .or_else(|| places.first().map(|p| p.path.clone()))
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }));
        let mut d = FileDialog {
            mode,
            title: title.to_string(),
            filters: if filters.is_empty() { vec![Filter::all()] } else { filters },
            filter: 0,
            dir: PathBuf::new(),
            entries: Vec::new(),
            sel: Vec::new(),
            cursor: None,
            anchor: None,
            top: 0,
            name: TextEdit::new(name),
            path: TextEdit::default(),
            focus: if mode == Mode::Save { Focus::Name } else { Focus::List },
            places,
            sort: (Col::Name, true),
            error: None,
            replace: None,
            hot: None,
            hits: Vec::new(),
            rows_shown: 10,
            list: Rect::default(),
            track: Rect::default(),
            name_box: Rect::default(),
            path_box: Rect::default(),
            name_at: Vec::new(),
            path_at: Vec::new(),
            drag: None,
            last_click: None,
            typed: (String::new(), None),
            selecting: false,
            pointer: (-1.0, -1.0),
        };
        d.name.select_all();
        // In Save, the name without its extension is selected, to type over.
        if mode == Mode::Save {
            if let Some(dot) = name.rfind('.').filter(|&i| i > 0) {
                d.name.anchor = 0;
                d.name.caret = dot;
            }
        }
        d.go(&start);
        d
    }

    /// The folder shown.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Shows `dir`; false (and the reason under the list) when it cannot be read.
    fn go(&mut self, dir: &Path) -> bool {
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) => {
                self.error = Some(tf("Cannot open {}: {}", &[&dir.display().to_string(), &e.to_string()]));
                return false;
            }
        };
        let mut entries = Vec::new();
        for e in rd.flatten() {
            let path = e.path();
            // Through a link, to show what it points to (a folder or a file).
            let Ok(meta) = std::fs::metadata(&path).or_else(|_| e.metadata()) else { continue };
            if rt_sys::places::is_hidden(&path, &meta) {
                continue;
            }
            entries.push(Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified: meta.modified().ok(),
            });
        }
        let old = std::mem::replace(&mut self.dir, dir.to_path_buf());
        let filter = &self.filters[self.filter];
        let folders_only = self.mode == Mode::Folder;
        entries.retain(|e| e.dir || (!folders_only && filter.takes(&e.name)));
        self.entries = entries;
        self.sort_entries();
        self.sel.clear();
        (self.cursor, self.anchor, self.top) = (None, None, 0);
        self.error = None;
        // Coming up from a folder: that folder is selected.
        if let Some(i) = old.parent().filter(|p| *p == dir).and_then(|_| old.file_name()).and_then(|n| {
            let n = n.to_string_lossy();
            self.entries.iter().position(|e| e.name == n)
        }) {
            self.select_one(i);
        }
        self.path = TextEdit::new(&self.dir.display().to_string());
        if self.focus == Focus::Path {
            self.focus = Focus::List;
        }
        if let Ok(mut l) = LAST.lock() {
            *l = Some(self.dir.clone());
        }
        true
    }

    fn sort_entries(&mut self) {
        let (col, up) = self.sort;
        self.entries.sort_by(|a, b| {
            let by = match col {
                Col::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                Col::Date => a.modified.cmp(&b.modified),
                Col::Size => a.size.cmp(&b.size),
            };
            b.dir.cmp(&a.dir).then(if up { by } else { by.reverse() }).then_with(|| a.name.cmp(&b.name))
        });
    }

    fn up(&mut self) -> Outcome {
        match self.dir.parent().map(Path::to_path_buf) {
            Some(p) => {
                self.go(&p);
                Outcome::Redraw
            }
            None => Outcome::Nothing,
        }
    }

    fn select_one(&mut self, i: usize) {
        self.sel = vec![i];
        self.cursor = Some(i);
        self.anchor = Some(i);
        self.show_row(i);
        self.name_from_selection();
    }

    fn show_row(&mut self, i: usize) {
        let n = self.rows_shown.max(1);
        if i < self.top {
            self.top = i;
        } else if i >= self.top + n {
            self.top = i + 1 - n;
        }
    }

    /// The name box shows the selected files (Open, Save) or folder (Folder).
    fn name_from_selection(&mut self) {
        let names: Vec<&str> = self
            .sel
            .iter()
            .filter_map(|&i| self.entries.get(i))
            .filter(|e| e.dir == (self.mode == Mode::Folder))
            .map(|e| e.name.as_str())
            .collect();
        let text = match names.as_slice() {
            [] => return,
            [one] => one.to_string(),
            many => many.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" "),
        };
        self.name = TextEdit::new(&text);
    }

    /// The names in the name box: one, or several in quotes.
    fn typed_names(&self) -> Vec<String> {
        let t = self.name.text.trim();
        if !t.starts_with('"') {
            return if t.is_empty() { Vec::new() } else { vec![t.to_string()] };
        }
        t.split('"').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
    }

    /// The primary button (or Enter in the name box).
    fn accept(&mut self) -> Outcome {
        self.error = None;
        let names = self.typed_names();
        match self.mode {
            Mode::Folder => {
                let chosen = match names.first() {
                    Some(n) => self.dir.join(n),
                    None => self.dir.clone(),
                };
                if chosen.is_dir() {
                    return self.done(vec![chosen]);
                }
                self.error = Some(tf("{} is not a folder.", &[&chosen.display().to_string()]));
                Outcome::Redraw
            }
            Mode::Open { multi } => {
                if names.is_empty() {
                    return match self.cursor.and_then(|i| self.entries.get(i)) {
                        Some(e) if e.dir => {
                            let p = self.dir.join(&e.name);
                            self.go(&p);
                            Outcome::Redraw
                        }
                        _ => Outcome::Nothing,
                    };
                }
                let paths: Vec<PathBuf> = names.iter().map(|n| self.dir.join(n)).collect();
                if let [one] = paths.as_slice() {
                    if one.is_dir() {
                        let one = one.clone();
                        self.go(&one);
                        self.name.clear();
                        return Outcome::Redraw;
                    }
                }
                if let Some(missing) = paths.iter().find(|p| !p.is_file()) {
                    self.error = Some(tf("{} is not there.", &[&missing.display().to_string()]));
                    return Outcome::Redraw;
                }
                if !multi && paths.len() > 1 {
                    self.error = Some(tr("Choose one file.").to_string());
                    return Outcome::Redraw;
                }
                self.done(paths)
            }
            Mode::Save => {
                let Some(n) = names.first() else {
                    self.error = Some(tr("Type a name for the file.").to_string());
                    self.focus = Focus::Name;
                    return Outcome::Redraw;
                };
                let mut p = self.dir.join(n);
                if p.is_dir() {
                    self.go(&p);
                    self.name.clear();
                    return Outcome::Redraw;
                }
                if p.extension().is_none() {
                    if let Some(ext) = self.filters[self.filter].extension() {
                        p.set_extension(ext);
                    }
                }
                if !p.parent().is_some_and(Path::is_dir) {
                    self.error = Some(tf("{} is not a folder.", &[&p.parent().unwrap_or(&p).display().to_string()]));
                    return Outcome::Redraw;
                }
                if p.exists() {
                    let name = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let q = crate::message::Message::question(
                        &self.title,
                        &tf("{} already exists.\nDo you want to replace it?", &[&name]),
                        tr("Yes"),
                        tr("No"),
                    )
                    .with_icon(crate::message::Icon::Warning);
                    self.replace = Some((p, q));
                    return Outcome::Redraw;
                }
                self.done(vec![p])
            }
        }
    }

    fn done(&mut self, paths: Vec<PathBuf>) -> Outcome {
        if let Ok(mut l) = LAST.lock() {
            *l = Some(self.dir.clone());
        }
        Outcome::Chosen(paths)
    }

    /// A row opened (double click, Enter): into a folder, or the file chosen.
    fn open_row(&mut self, i: usize) -> Outcome {
        let Some(e) = self.entries.get(i).cloned() else { return Outcome::Nothing };
        if e.dir {
            let p = self.dir.join(&e.name);
            self.go(&p);
            if self.mode != Mode::Save {
                self.name.clear();
            }
            return Outcome::Redraw;
        }
        self.select_one(i);
        self.accept()
    }

    // ------------------------------------------------------------ drawing

    /// Draws the dialog over what is in `g`, centred in `full`.
    pub fn draw(&mut self, g: &mut Gfx, full: Rect, pal: &Palette, s: f32) {
        let t = *pal;
        g.fill_rect(full, Color::rgba(0x000000, if is_dark(&t) { 0x90 } else { 0x60 }));
        let w = (860.0 * s).min(full.w - 24.0 * s).max(200.0 * s);
        let h = (580.0 * s).min(full.h - 24.0 * s).max(200.0 * s);
        let panel = Rect::new((full.x + (full.w - w) / 2.0).round(), (full.y + (full.h - h) / 2.0).round(), w.round(), h.round());
        let rad = (8.0 * s).round();
        for i in 1..=4 {
            let d = i as f32 * s;
            g.fill_rrect(
                Rect::new(panel.x - d, panel.y - d + 2.0 * s, panel.w + 2.0 * d, panel.h + 2.0 * d),
                rad + d,
                Color::rgba(0, 0x18),
            );
        }
        g.fill_rrect(panel, rad, t.bg);
        g.stroke_rrect(panel, rad, 1.0, t.border);
        let hot = if self.replace.is_some() { None } else { self.hot };
        let mut p = Painter::new(g, pal, s, hot, full);
        let pad = (14.0 * s).round();
        let mut area = Rect::new(panel.x + pad, panel.y + pad, panel.w - 2.0 * pad, panel.h - 2.0 * pad);

        // The title.
        let title = area.take_top((28.0 * s).round());
        p.label(&self.title, title, 15.0, FontId::Semibold, t.text);
        area.take_top((6.0 * s).round());

        // Up, and the path.
        let bar = area.take_top((30.0 * s).round());
        let up = Rect::new(bar.x, bar.y, (34.0 * s).round(), bar.h);
        p.button(up, "", Hit::Up, self.dir.parent().is_some(), false);
        draw_arrow_up(p.g, up, s, if self.dir.parent().is_some() { t.text } else { t.dim });
        self.path_box = Rect::new(up.right() + (8.0 * s).round(), bar.y, bar.right() - up.right() - (8.0 * s).round(), bar.h);
        if self.focus == Focus::Path {
            self.path_at = edit_box(&mut p, self.path_box, &self.path, true, Hit::Path);
        } else {
            let r = self.path_box;
            p.g.fill_rrect(r, (4.0 * s).round(), t.field);
            p.g.stroke_rrect(r.inset(0.5), (4.0 * s).round(), 1.0, t.border);
            if p.hot == Some(Hit::Path) {
                p.g.fill_rrect(r, (4.0 * s).round(), t.hover);
            }
            let inner = Rect::new(r.x + (8.0 * s).round(), r.y, r.w - (16.0 * s).round(), r.h);
            let shown = ellipsize_middle(p.g, &self.dir.display().to_string(), inner.w, 12.5 * s, FontId::Regular);
            p.g.text_in(&shown, inner, 12.5 * s, FontId::Regular, t.text, Align::Left);
            p.hit(r, Hit::Path);
        }
        area.take_top((10.0 * s).round());

        // The bottom: the name, the kind of file, the buttons.
        let buttons = area.take_bottom((30.0 * s).round());
        area.take_bottom((10.0 * s).round());
        let name_row = area.take_bottom((30.0 * s).round());
        area.take_bottom((10.0 * s).round());
        let label = match self.mode {
            Mode::Folder => tr("Folder:"),
            _ => tr("File name:"),
        };
        let lw = p.g.measure(label, 12.5 * s, FontId::Regular) + (10.0 * s).round();
        p.label(label, Rect::new(name_row.x, name_row.y, lw, name_row.h), 12.5, FontId::Regular, t.text);
        let filter_w = if self.mode == Mode::Folder { 0.0 } else { (name_row.w * 0.32).min(260.0 * s).round() };
        self.name_box =
            Rect::new(name_row.x + lw, name_row.y, name_row.w - lw - if filter_w > 0.0 { filter_w + 8.0 * s } else { 0.0 }, name_row.h);
        self.name_at = edit_box(&mut p, self.name_box, &self.name, self.focus == Focus::Name, Hit::Name);
        if filter_w > 0.0 {
            let r = Rect::new(name_row.right() - filter_w, name_row.y, filter_w, name_row.h);
            let f = &self.filters[self.filter];
            let text = format!("{} ({})", f.name, f.patterns.join(";"));
            let many = self.filters.len() > 1;
            p.button(r, "", Hit::Filter, many, false);
            let inner = Rect::new(r.x + (8.0 * s).round(), r.y, r.w - (26.0 * s).round(), r.h);
            p.label(&text, inner, 12.0, FontId::Regular, if many { t.text } else { t.dim });
            if many {
                draw_chevron(p.g, Rect::new(r.right() - (20.0 * s).round(), r.y, (14.0 * s).round(), r.h), s, t.dim);
            }
        }
        let primary = match self.mode {
            Mode::Open { .. } => tr("Open"),
            Mode::Save => tr("Save"),
            Mode::Folder => tr("Select Folder"),
        };
        let cancel = tr("Cancel");
        let (bw1, bw2) = (p.text_width(primary, 96.0).round(), p.text_width(cancel, 96.0).round());
        let cancel_r = Rect::new(buttons.right() - bw2, buttons.y, bw2, buttons.h);
        let primary_r = Rect::new(cancel_r.x - (8.0 * s).round() - bw1, buttons.y, bw1, buttons.h);
        p.button(primary_r, primary, Hit::Primary, true, true);
        p.button(cancel_r, cancel, Hit::Cancel, true, false);
        if let Some(e) = &self.error {
            let r = Rect::new(buttons.x, buttons.y, primary_r.x - buttons.x - 8.0 * s, buttons.h);
            p.label(e, r, 12.0, FontId::Regular, t.warn);
        }

        // The places on the left.
        let side_w = (area.w * 0.24).clamp(120.0 * s, 210.0 * s).round();
        let side = area.take_left(side_w);
        area.take_left((10.0 * s).round());
        p.g.fill_rrect(side, (6.0 * s).round(), t.panel);
        let row_h = (26.0 * s).round();
        let mut y = side.y + (4.0 * s).round();
        let mut last_kind_drive = false;
        for (i, pl) in self.places.iter().enumerate() {
            let drive = matches!(pl.kind, Kind::Drive | Kind::Removable | Kind::Network);
            if drive && !last_kind_drive && i > 0 {
                y += (6.0 * s).round();
                p.g.fill_rect(Rect::new(side.x + 8.0 * s, y - (3.0 * s).round(), side.w - 16.0 * s, 1.0), t.border);
            }
            last_kind_drive = drive;
            if y + row_h > side.bottom() {
                break;
            }
            let r = Rect::new(side.x + (4.0 * s).round(), y, side.w - (8.0 * s).round(), row_h);
            let here = pl.path == self.dir;
            if here {
                p.g.fill_rrect(r, (4.0 * s).round(), t.accent.with_alpha(0x38));
            } else if p.hot == Some(Hit::Place(i)) {
                p.g.fill_rrect(r, (4.0 * s).round(), t.hover);
            }
            let icon = Rect::new(r.x + (6.0 * s).round(), r.y, (18.0 * s).round(), r.h);
            draw_place_icon(p.g, icon, pl.kind, s, &t);
            let text = place_name(pl);
            let tr_ = Rect::new(icon.right() + (6.0 * s).round(), r.y, r.right() - icon.right() - (8.0 * s).round(), r.h);
            p.label(&text, tr_, 12.5, FontId::Regular, t.text);
            p.hit(r, Hit::Place(i));
            y += row_h;
        }

        // The list.
        let list = area;
        p.g.fill_rrect(list, (6.0 * s).round(), t.field);
        p.g.stroke_rrect(list.inset(0.5), (6.0 * s).round(), 1.0, t.border);
        let mut inner = list.inset((1.0 * s).round());
        let head = inner.take_top((28.0 * s).round());
        let bar_w = (10.0 * s).round();
        let track = inner.take_right(bar_w);
        self.list = inner;
        let (date_w, size_w) = ((128.0 * s).round(), (86.0 * s).round());
        let name_w = (head.w - bar_w - date_w - size_w).max(40.0 * s);
        let cols = [
            (Col::Name, tr("Name"), name_w, Align::Left),
            (Col::Date, tr("Date modified"), date_w, Align::Left),
            (Col::Size, tr("Size"), size_w, Align::Right),
        ];
        let mut x = head.x;
        for (col, text, cw, align) in &cols {
            let r = Rect::new(x, head.y, *cw, head.h);
            if p.hot == Some(Hit::Header(*col)) {
                p.g.fill_rect(r, t.hover);
            }
            let inner = Rect::new(r.x + (10.0 * s).round(), r.y, r.w - (20.0 * s).round(), r.h);
            let mut label = ellipsize(p.g, text, inner.w - 14.0 * s, 12.0 * s, FontId::Semibold);
            if self.sort.0 == *col {
                label.push_str(if self.sort.1 { " ▲" } else { " ▼" });
            }
            p.g.text_in(&label, inner, 12.0 * s, FontId::Semibold, t.dim, *align);
            p.hit(r, Hit::Header(*col));
            x += cw;
        }
        p.g.fill_rect(Rect::new(head.x, head.bottom() - 1.0, head.w, 1.0), t.border);
        let rh = (24.0 * s).round();
        self.rows_shown = ((inner.h / rh).floor() as usize).max(1);
        let max_top = self.entries.len().saturating_sub(self.rows_shown);
        self.top = self.top.min(max_top);
        p.hit(inner, Hit::List);
        p.g.set_clip(Some(inner));
        for (k, i) in (self.top..self.entries.len()).take(self.rows_shown + 1).enumerate() {
            let e = &self.entries[i];
            let r = Rect::new(inner.x, inner.y + k as f32 * rh, inner.w, rh);
            if self.sel.contains(&i) {
                p.g.fill_rect(r, t.accent.with_alpha(if self.focus == Focus::List { 0x48 } else { 0x28 }));
            } else if p.hot == Some(Hit::Row(i)) {
                p.g.fill_rect(r, t.hover);
            }
            if self.cursor == Some(i) && self.focus == Focus::List && self.sel.len() != 1 {
                p.g.stroke_rrect(r.inset(1.0), 2.0, 1.0, t.accent);
            }
            let icon = Rect::new(r.x + (10.0 * s).round(), r.y, (18.0 * s).round(), r.h);
            if e.dir {
                draw_folder(p.g, icon, s, &t);
            } else {
                draw_file(p.g, icon, s, &t);
            }
            let nr = Rect::new(icon.right() + (6.0 * s).round(), r.y, name_w - (icon.right() - r.x) - (12.0 * s).round(), r.h);
            p.label(&e.name, nr, 12.5, FontId::Regular, t.text);
            let date = e
                .modified
                .and_then(rt_sys::places::local_time_of)
                .map_or_else(String::new, |d| format!("{:04}-{:02}-{:02} {:02}:{:02}", d.year, d.month, d.day, d.hour, d.minute));
            let dr = Rect::new(r.x + name_w + (10.0 * s).round(), r.y, date_w - (20.0 * s).round(), r.h);
            p.label(&date, dr, 12.0, FontId::Regular, t.dim);
            if !e.dir {
                let sr = Rect::new(r.x + name_w + date_w + (10.0 * s).round(), r.y, size_w - (20.0 * s).round(), r.h);
                let text = size_kb(e.size);
                p.g.text_in(&text, sr, 12.0 * s, FontId::Regular, t.dim, Align::Right);
            }
            p.hit(r.intersect(&inner), Hit::Row(i));
        }
        p.g.set_clip(None);
        if self.entries.is_empty() {
            let text = if self.mode == Mode::Folder { tr("No folders here.") } else { tr("This folder is empty.") };
            p.g.text_in(text, Rect::new(inner.x, inner.y + rh, inner.w, rh), 12.5 * s, FontId::Italic, t.dim, Align::Center);
        }
        // The scroll bar.
        self.track = track;
        if self.entries.len() > self.rows_shown {
            p.hit(track, Hit::Track);
            let thumb = thumb_rect(track, self.top, self.rows_shown, self.entries.len(), s);
            let c = if p.hot == Some(Hit::Thumb) || self.drag.is_some() { t.dim } else { t.border };
            p.g.fill_rrect(thumb.inset((2.0 * s).round()), (3.0 * s).round(), c);
            p.hit(thumb, Hit::Thumb);
        }
        self.hits = std::mem::take(&mut p.hits);

        if let Some((_, q)) = &mut self.replace {
            let st = DialogStyle { dark: is_dark(pal), text: t.text, dim: t.dim, border: t.border };
            q.draw(g, full, &st, s);
        }
    }

    // ------------------------------------------------------------ input

    /// The window's event, while the dialog shows: None for those it leaves
    /// to the window (size, drawing, closing, the modifier keys…), which the
    /// window then handles as usual; the pointer, the wheel and the keys go
    /// to the dialog only.
    pub fn window_event(&mut self, event: &winit::event::WindowEvent, mods: winit::keyboard::ModifiersState) -> Option<Outcome> {
        use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
        Some(match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = (position.x as f32, position.y as f32);
                self.mouse_move(self.pointer.0, self.pointer.1)
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.press(self.pointer.0, self.pointer.1, mods.control_key(), mods.shift_key())
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.release(),
            WindowEvent::MouseInput { .. } | WindowEvent::DroppedFile(_) => Outcome::Nothing,
            WindowEvent::MouseWheel { delta, .. } => self.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.text.as_deref(), mods.control_key(), mods.shift_key(), mods.alt_key())
            }
            WindowEvent::KeyboardInput { .. } => Outcome::Nothing,
            _ => return None,
        })
    }

    /// The pointer moved; Redraw when what it is on changed.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> Outcome {
        if let Some((y0, top0)) = self.drag {
            let rh = self.track.h / self.entries.len().max(1) as f32;
            let top = (top0 as f32 + (y - y0) / rh.max(0.01)).round().max(0.0) as usize;
            let top = top.min(self.entries.len().saturating_sub(self.rows_shown));
            if top != self.top {
                self.top = top;
                return Outcome::Redraw;
            }
            return Outcome::Nothing;
        }
        if self.selecting {
            let focus = self.focus;
            let at = self.text_offset(focus == Focus::Path, x);
            let edit = if focus == Focus::Path { &mut self.path } else { &mut self.name };
            if edit.caret != at {
                edit.set_caret(at, true);
                return Outcome::Redraw;
            }
            return Outcome::Nothing;
        }
        let hot = Painter::hit_at(&self.hits, x, y).filter(|h| !matches!(h, Hit::List | Hit::Track));
        if hot != self.hot {
            self.hot = hot;
            return Outcome::Redraw;
        }
        Outcome::Nothing
    }

    /// Where the caret goes for a click at `x` in the path box or the name box.
    fn text_offset(&self, path: bool, x: f32) -> usize {
        let at = if path { &self.path_at } else { &self.name_at };
        at.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |a| a.0)
    }

    /// A press of the left button; `ctrl`/`shift` add to the selection (Open with several).
    pub fn press(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) -> Outcome {
        if let Some((path, q)) = &self.replace {
            return match q.answer_at(x, y) {
                Some(true) => {
                    let p = path.clone();
                    self.replace = None;
                    self.done(vec![p])
                }
                Some(false) => {
                    self.replace = None;
                    self.focus = Focus::Name;
                    Outcome::Redraw
                }
                None => Outcome::Nothing,
            };
        }
        let hit = Painter::hit_at(&self.hits, x, y);
        if hit != Some(Hit::Path) && self.focus == Focus::Path {
            self.focus = Focus::List;
            self.path = TextEdit::new(&self.dir.display().to_string());
        }
        self.error = None;
        match hit {
            None => Outcome::Nothing,
            Some(Hit::Up) => self.up(),
            Some(Hit::Path) => {
                if self.focus != Focus::Path {
                    self.focus = Focus::Path;
                    self.path.select_all();
                } else {
                    let at = self.text_offset(true, x);
                    self.path.set_caret(at, shift);
                    self.selecting = true;
                }
                Outcome::Redraw
            }
            Some(Hit::Name) => {
                self.focus = Focus::Name;
                let at = self.text_offset(false, x);
                self.name.set_caret(at, shift);
                self.selecting = true;
                Outcome::Redraw
            }
            Some(Hit::Place(i)) => {
                if let Some(p) = self.places.get(i).map(|p| p.path.clone()) {
                    self.go(&p);
                }
                Outcome::Redraw
            }
            Some(Hit::Header(col)) => {
                self.sort = if self.sort.0 == col { (col, !self.sort.1) } else { (col, col == Col::Name) };
                let chosen: Vec<String> = self.sel.iter().filter_map(|&i| self.entries.get(i).map(|e| e.name.clone())).collect();
                self.sort_entries();
                self.sel = self.entries.iter().enumerate().filter(|(_, e)| chosen.contains(&e.name)).map(|(i, _)| i).collect();
                self.cursor = self.sel.first().copied();
                self.anchor = self.cursor;
                Outcome::Redraw
            }
            Some(Hit::Row(i)) => {
                self.focus = Focus::List;
                let now = Instant::now();
                let double = self.last_click.is_some_and(|(t, j)| j == i && now.duration_since(t) < Duration::from_millis(500));
                self.last_click = Some((now, i));
                if double {
                    self.last_click = None;
                    return self.open_row(i);
                }
                let multi = matches!(self.mode, Mode::Open { multi: true });
                if multi && shift {
                    let a = self.anchor.unwrap_or(i);
                    self.sel = (a.min(i)..=a.max(i)).collect();
                    self.cursor = Some(i);
                } else if multi && ctrl {
                    if let Some(k) = self.sel.iter().position(|&j| j == i) {
                        self.sel.remove(k);
                    } else {
                        self.sel.push(i);
                    }
                    self.cursor = Some(i);
                    self.anchor = Some(i);
                } else {
                    self.select_one(i);
                    return Outcome::Redraw;
                }
                self.name_from_selection();
                Outcome::Redraw
            }
            Some(Hit::List) => {
                self.focus = Focus::List;
                self.sel.clear();
                Outcome::Redraw
            }
            Some(Hit::Filter) => {
                self.filter = (self.filter + 1) % self.filters.len();
                let d = self.dir.clone();
                self.go(&d);
                Outcome::Redraw
            }
            Some(Hit::Primary) => self.accept(),
            Some(Hit::Cancel) => Outcome::Cancelled,
            Some(Hit::Thumb) => {
                self.drag = Some((y, self.top));
                Outcome::Redraw
            }
            Some(Hit::Track) => {
                let thumb = thumb_rect(self.track, self.top, self.rows_shown, self.entries.len(), 1.0);
                let page = self.rows_shown.saturating_sub(1).max(1);
                self.scroll_by(if y < thumb.y { -(page as i32) } else { page as i32 })
            }
        }
    }

    /// The left button went up.
    pub fn release(&mut self) -> Outcome {
        let was = self.drag.is_some() || self.selecting;
        self.drag = None;
        self.selecting = false;
        if was {
            Outcome::Redraw
        } else {
            Outcome::Nothing
        }
    }

    /// The wheel: `lines` up (positive) or down.
    pub fn wheel(&mut self, lines: f32) -> Outcome {
        self.scroll_by(-(lines * 3.0).round() as i32)
    }

    fn scroll_by(&mut self, rows: i32) -> Outcome {
        let max = self.entries.len().saturating_sub(self.rows_shown) as i32;
        let top = (self.top as i32 + rows).clamp(0, max.max(0)) as usize;
        if top == self.top {
            return Outcome::Nothing;
        }
        self.top = top;
        Outcome::Redraw
    }

    /// A key, with the text it types (if any).
    pub fn key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool, alt: bool) -> Outcome {
        if self.replace.is_some() {
            return match crate::message::Message::answer_on(key) {
                Some(yes) => {
                    let (path, _) = self.replace.take().expect("asked");
                    if yes {
                        self.done(vec![path])
                    } else {
                        self.focus = Focus::Name;
                        Outcome::Redraw
                    }
                }
                None => Outcome::Nothing,
            };
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                if self.focus == Focus::Path {
                    self.focus = Focus::List;
                    self.path = TextEdit::new(&self.dir.display().to_string());
                    return Outcome::Redraw;
                }
                return Outcome::Cancelled;
            }
            Key::Named(NamedKey::Tab) => {
                self.focus = match (self.focus, shift) {
                    (Focus::List, false) | (Focus::Path, true) => Focus::Name,
                    (Focus::Name, false) | (Focus::List, true) => Focus::Path,
                    (Focus::Path, false) | (Focus::Name, true) => Focus::List,
                };
                if self.focus == Focus::Path {
                    self.path.select_all();
                }
                return Outcome::Redraw;
            }
            Key::Named(NamedKey::ArrowUp) if alt => return self.up(),
            Key::Named(NamedKey::F5) => {
                let d = self.dir.clone();
                self.go(&d);
                return Outcome::Redraw;
            }
            _ => {}
        }
        self.error = None;
        match self.focus {
            Focus::List => self.list_key(key, text, ctrl, shift),
            Focus::Name | Focus::Path => self.edit_key(key, text, ctrl, shift),
        }
    }

    fn list_key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool) -> Outcome {
        let n = self.entries.len();
        let page = self.rows_shown.saturating_sub(1).max(1);
        let to = |c: Option<usize>, d: i64| -> usize { (c.map_or(-1, |c| c as i64) + d).clamp(0, n.saturating_sub(1) as i64) as usize };
        let target = match key {
            Key::Named(NamedKey::ArrowDown) => Some(to(self.cursor, 1)),
            Key::Named(NamedKey::ArrowUp) => Some(to(self.cursor, -1).min(self.cursor.unwrap_or(0))),
            Key::Named(NamedKey::PageDown) => Some(to(self.cursor, page as i64)),
            Key::Named(NamedKey::PageUp) => Some(to(self.cursor, -(page as i64))),
            Key::Named(NamedKey::Home) => Some(0),
            Key::Named(NamedKey::End) => Some(n.saturating_sub(1)),
            Key::Named(NamedKey::Enter) => {
                return match self.cursor {
                    Some(i) if self.sel.len() <= 1 => self.open_row(i),
                    _ => self.accept(),
                };
            }
            Key::Named(NamedKey::Backspace) => return self.up(),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") && matches!(self.mode, Mode::Open { multi: true }) => {
                self.sel = (0..n).filter(|&i| !self.entries[i].dir).collect();
                self.name_from_selection();
                return Outcome::Redraw;
            }
            _ => None,
        };
        if let Some(i) = target {
            if n == 0 {
                return Outcome::Nothing;
            }
            if shift && matches!(self.mode, Mode::Open { multi: true }) {
                let a = self.anchor.unwrap_or(i);
                self.sel = (a.min(i)..=a.max(i)).collect();
                self.cursor = Some(i);
                self.show_row(i);
                self.name_from_selection();
            } else {
                self.select_one(i);
            }
            return Outcome::Redraw;
        }
        // Letters go to the first name that starts with what was typed.
        if let Some(t) = text.filter(|t| !ctrl && !t.chars().any(char::is_control)) {
            let now = Instant::now();
            if self.typed.1.is_none_or(|at| now.duration_since(at) > Duration::from_millis(900)) {
                self.typed.0.clear();
            }
            self.typed = (format!("{}{}", self.typed.0, t.to_lowercase()), Some(now));
            if let Some(i) = self.entries.iter().position(|e| e.name.to_lowercase().starts_with(&self.typed.0)) {
                self.select_one(i);
            }
            return Outcome::Redraw;
        }
        Outcome::Nothing
    }

    fn edit_key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool) -> Outcome {
        let path = self.focus == Focus::Path;
        let edit = if path { &mut self.path } else { &mut self.name };
        match key {
            Key::Named(NamedKey::Enter) => {
                if path {
                    let typed = PathBuf::from(self.path.text.trim());
                    let target = if typed.is_absolute() { typed } else { self.dir.join(typed) };
                    if target.is_dir() {
                        self.go(&target);
                    } else if target.is_file() && self.mode != Mode::Folder {
                        let (dir, name) =
                            (target.parent().map(Path::to_path_buf), target.file_name().map(|n| n.to_string_lossy().into_owned()));
                        if let (Some(dir), Some(name)) = (dir, name) {
                            self.go(&dir);
                            self.name = TextEdit::new(&name);
                            return self.accept();
                        }
                    } else {
                        self.error = Some(tf("{} is not a folder.", &[&target.display().to_string()]));
                    }
                    return Outcome::Redraw;
                }
                return self.accept();
            }
            Key::Named(NamedKey::ArrowLeft) => edit.move_caret(true, false, ctrl, shift),
            Key::Named(NamedKey::ArrowRight) => edit.move_caret(false, false, ctrl, shift),
            Key::Named(NamedKey::Home) => edit.move_caret(true, true, false, shift),
            Key::Named(NamedKey::End) => edit.move_caret(false, true, false, shift),
            Key::Named(NamedKey::Backspace) => edit.delete(false, ctrl),
            Key::Named(NamedKey::Delete) => edit.delete(true, ctrl),
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) if !path => {
                self.focus = Focus::List;
                return self.list_key(key, None, false, false);
            }
            Key::Character(c) if ctrl => match c.to_lowercase().as_str() {
                "a" => edit.select_all(),
                "c" => {
                    rt_sys::set_clipboard_text(edit.selected_text());
                }
                "x" => {
                    let cut = edit.cut();
                    rt_sys::set_clipboard_text(&cut);
                }
                "v" => {
                    if let Some(t) = rt_sys::clipboard_text() {
                        edit.insert(&t);
                    }
                }
                _ => return Outcome::Nothing,
            },
            _ => match text.filter(|t| !t.chars().any(char::is_control)) {
                Some(t) => edit.insert(t),
                None => return Outcome::Nothing,
            },
        }
        Outcome::Redraw
    }
}

/// A text box with its selection and caret. Returns where each character
/// boundary was drawn (byte offset, x), to place the caret by a click.
fn edit_box(p: &mut Painter<'_, Hit>, r: Rect, e: &TextEdit, focus: bool, h: Hit) -> Vec<(usize, f32)> {
    let t = *p.t;
    let s = p.s;
    let rad = (4.0 * s).round();
    p.g.fill_rrect(r, rad, t.field);
    p.g.stroke_rrect(r.inset(0.5), rad, if focus { 1.5 } else { 1.0 }, if focus { t.accent } else { t.border });
    let inner = Rect::new(r.x + 8.0 * s, r.y, r.w - 16.0 * s, r.h);
    let px = 12.5 * s;
    // Shifted left when the caret would be past the right edge.
    let caret_x = p.g.measure(&e.text[..e.caret.min(e.text.len())], px, FontId::Regular);
    let shift = (caret_x - inner.w + 4.0 * s).max(0.0);
    p.g.set_clip(Some(inner));
    if focus {
        if let Some((a, b)) = e.selection() {
            let xa = p.g.measure(&e.text[..a], px, FontId::Regular);
            let xb = p.g.measure(&e.text[..b], px, FontId::Regular);
            p.g.fill_rect(Rect::new(inner.x + xa - shift, r.y + 5.0 * s, xb - xa, r.h - 10.0 * s), t.accent.with_alpha(0x60));
        }
    }
    let (asc, _) = p.g.metrics(px, FontId::Regular);
    let base = (r.y + (r.h + asc) / 2.0 - px * 0.12).round();
    p.g.text(&e.text, inner.x - shift, base, px, FontId::Regular, t.text);
    if focus {
        let cx = (inner.x + caret_x - shift).round();
        p.g.fill_rect(Rect::new(cx, r.y + 6.0 * s, (1.0 * s).max(1.0), r.h - 12.0 * s), t.text);
    }
    p.g.set_clip(None);
    p.hit(r, h);
    let mut at = vec![(0, inner.x - shift)];
    let mut x = inner.x - shift;
    for (i, c) in e.text.char_indices() {
        x += p.g.advance(c, px, FontId::Regular);
        at.push((i + c.len_utf8(), x));
    }
    at
}

fn thumb_rect(track: Rect, top: usize, shown: usize, total: usize, s: f32) -> Rect {
    if total == 0 {
        return track;
    }
    let h = (track.h * shown as f32 / total as f32).max(24.0 * s).min(track.h);
    let max_top = total.saturating_sub(shown).max(1) as f32;
    let y = track.y + (track.h - h) * (top as f32 / max_top).min(1.0);
    Rect::new(track.x, y, track.w, h)
}

fn is_dark(t: &Palette) -> bool {
    let c = t.bg;
    (u32::from(c.r) + u32::from(c.g) + u32::from(c.b)) < 3 * 128
}

/// A size as Explorer shows it: in KB, rounded up.
fn size_kb(bytes: u64) -> String {
    let kb = bytes.div_ceil(1024);
    let (_, thousands) = rt_core::i18n::lang().separators();
    let digits = kb.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(c);
    }
    format!("{out} {}", tr("KB"))
}

fn place_name(p: &Place) -> String {
    match p.kind {
        Kind::Home => p.path.file_name().map_or_else(|| tr("Home").to_string(), |n| n.to_string_lossy().into_owned()),
        Kind::Desktop => tr("Desktop").to_string(),
        Kind::Documents => tr("Documents").to_string(),
        Kind::Downloads => tr("Downloads").to_string(),
        Kind::Pictures => tr("Pictures").to_string(),
        Kind::Music => tr("Music").to_string(),
        Kind::Videos => tr("Videos").to_string(),
        Kind::Drive | Kind::Removable | Kind::Network => p.name.clone(),
    }
}

// ------------------------------------------------------------ icons

fn folder_color(t: &Palette) -> Color {
    if is_dark(t) {
        Color::rgb(0xE0B04A)
    } else {
        Color::rgb(0xE8A800)
    }
}

/// A folder: a tab and a body.
fn draw_folder(g: &mut Gfx, r: Rect, s: f32, t: &Palette) {
    let c = folder_color(t);
    let (w, h) = ((16.0 * s).round(), (12.0 * s).round());
    let (x, y) = (r.x + ((r.w - w) / 2.0).round(), (r.center_y() - h / 2.0).round());
    g.fill_rrect(Rect::new(x, y, (w * 0.45).round(), (4.0 * s).round()), 1.5 * s, c.mix(Color::rgb(0x000000), 0.15));
    g.fill_rrect(Rect::new(x, y + (2.0 * s).round(), w, h - (2.0 * s).round()), 1.5 * s, c);
}

/// A page with a folded corner.
fn draw_file(g: &mut Gfx, r: Rect, s: f32, t: &Palette) {
    let (w, h) = ((12.0 * s).round(), (15.0 * s).round());
    let (x, y) = (r.x + ((r.w - w) / 2.0).round(), (r.center_y() - h / 2.0).round());
    let fold = (4.0 * s).round();
    let pts = [(x, y), (x + w - fold, y), (x + w, y + fold), (x + w, y + h), (x, y + h)];
    g.fill_polygon(&pts, t.panel);
    g.polyline(&pts, 1.0 * s, t.dim, true);
    g.polyline(&[(x + w - fold, y), (x + w - fold, y + fold), (x + w, y + fold)], 1.0 * s, t.dim, false);
}

fn draw_place_icon(g: &mut Gfx, r: Rect, kind: Kind, s: f32, t: &Palette) {
    match kind {
        Kind::Drive | Kind::Removable | Kind::Network => {
            let (w, h) = ((16.0 * s).round(), (10.0 * s).round());
            let (x, y) = (r.x + ((r.w - w) / 2.0).round(), (r.center_y() - h / 2.0).round());
            let c = if kind == Kind::Network { t.accent } else { t.dim };
            g.stroke_rrect(Rect::new(x + 0.5, y + 0.5, w - 1.0, h - 1.0), 2.0 * s, 1.2 * s, c);
            g.fill_rect(Rect::new(x + 2.0 * s, y + h - 4.0 * s, w - 4.0 * s, 1.0 * s), c);
            g.fill_circle(x + w - 4.0 * s, y + 3.5 * s, 1.2 * s, if kind == Kind::Removable { t.accent } else { c });
        }
        Kind::Home => {
            let (cx, cy) = (r.x + r.w / 2.0, r.center_y());
            let pts = [(cx - 7.0 * s, cy - 0.5 * s), (cx, cy - 7.0 * s), (cx + 7.0 * s, cy - 0.5 * s)];
            g.polyline(&pts, 1.4 * s, t.dim, false);
            g.stroke_rrect(Rect::new(cx - 5.0 * s, cy - 2.0 * s, 10.0 * s, 8.0 * s), 1.0, 1.2 * s, t.dim);
        }
        Kind::Downloads => {
            let (cx, cy) = (r.x + r.w / 2.0, r.center_y());
            g.polyline(&[(cx, cy - 7.0 * s), (cx, cy + 3.0 * s)], 1.5 * s, t.accent, false);
            g.polyline(&[(cx - 4.0 * s, cy - 1.0 * s), (cx, cy + 3.0 * s), (cx + 4.0 * s, cy - 1.0 * s)], 1.5 * s, t.accent, false);
            g.fill_rect(Rect::new(cx - 6.0 * s, cy + 6.0 * s, 12.0 * s, 1.5 * s), t.accent);
        }
        _ => draw_folder(g, r, s, t),
    }
}

fn draw_arrow_up(g: &mut Gfx, r: Rect, s: f32, c: Color) {
    let (cx, cy) = (r.x + r.w / 2.0, r.center_y());
    g.polyline(&[(cx, cy - 6.0 * s), (cx, cy + 6.0 * s)], 1.5 * s, c, false);
    g.polyline(&[(cx - 5.0 * s, cy - 1.0 * s), (cx, cy - 6.0 * s), (cx + 5.0 * s, cy - 1.0 * s)], 1.5 * s, c, false);
}

fn draw_chevron(g: &mut Gfx, r: Rect, s: f32, c: Color) {
    let (cx, cy) = (r.x + r.w / 2.0, r.center_y());
    g.polyline(&[(cx - 4.0 * s, cy - 2.0 * s), (cx, cy + 2.0 * s), (cx + 4.0 * s, cy - 2.0 * s)], 1.3 * s, c, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Tmp {
            let p = std::env::temp_dir().join(format!("rt-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(p.join("sub")).unwrap();
            std::fs::write(p.join("a.csv"), b"1").unwrap();
            std::fs::write(p.join("b.txt"), b"22").unwrap();
            std::fs::write(p.join("C.CSV"), vec![0u8; 3000]).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(d: &FileDialog) -> Vec<&str> {
        d.entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn press_key(d: &mut FileDialog, k: NamedKey) -> Outcome {
        d.key(&Key::Named(k), None, false, false, false)
    }

    fn type_text(d: &mut FileDialog, s: &str) {
        for c in s.chars() {
            let t = c.to_string();
            d.key(&Key::Character(t.as_str().into()), Some(&t), false, false, false);
        }
    }

    #[test]
    fn wildcards() {
        assert!(wildcard("*.csv", "a.csv"));
        assert!(!wildcard("*.csv", "a.csvx"));
        assert!(wildcard("a?c*", "abcdef"));
        assert!(wildcard("*", ""));
        assert!(!wildcard("?", ""));
        let f = Filter::new("CSV", "*.CSV; *.txt");
        assert!(f.takes("x.Csv") && f.takes("y.TXT") && !f.takes("z.png"));
        assert_eq!(Filter::new("CSV", "*.csv").extension(), Some("csv"));
        assert_eq!(f.extension(), None);
    }

    #[test]
    fn lists_folders_first_through_the_filter() {
        let t = Tmp::new("list");
        let d = FileDialog::new(Mode::Open { multi: false }, "Open", Some(&t.0), vec![Filter::new("CSV", "*.csv")], "");
        assert_eq!(names(&d), ["sub", "a.csv", "C.CSV"]);
        let d = FileDialog::new(Mode::Folder, "Folder", Some(&t.0), vec![], "");
        assert_eq!(names(&d), ["sub"]);
        assert_eq!(size_kb(0), format!("0 {}", tr("KB")));
        assert_eq!(size_kb(3000), format!("3 {}", tr("KB")));
    }

    #[test]
    fn open_goes_into_folders_and_chooses_a_file() {
        let t = Tmp::new("open");
        let mut d = FileDialog::new(Mode::Open { multi: false }, "Open", Some(&t.0), vec![], "");
        assert_eq!(names(&d), ["sub", "a.csv", "b.txt", "C.CSV"]);
        // Down to the folder, Enter goes in; Backspace comes back with it selected.
        press_key(&mut d, NamedKey::ArrowDown);
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Redraw);
        assert_eq!(d.dir(), t.0.join("sub"));
        press_key(&mut d, NamedKey::Backspace);
        assert_eq!(d.dir(), t.0);
        assert_eq!(d.cursor, Some(0));
        // Typing "b" goes to b.txt; Enter chooses it.
        type_text(&mut d, "b");
        assert_eq!(d.cursor, Some(2));
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Chosen(vec![t.0.join("b.txt")]));
        // A name typed in the box.
        d.focus = Focus::Name;
        d.name = TextEdit::new("a.csv");
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Chosen(vec![t.0.join("a.csv")]));
        d.name = TextEdit::new("nothing.csv");
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Redraw);
        assert!(d.error.is_some());
        assert_eq!(press_key(&mut d, NamedKey::Escape), Outcome::Cancelled);
    }

    #[test]
    fn several_files_with_shift() {
        let t = Tmp::new("multi");
        let mut d = FileDialog::new(Mode::Open { multi: true }, "Open", Some(&t.0), vec![], "");
        press_key(&mut d, NamedKey::ArrowDown);
        press_key(&mut d, NamedKey::ArrowDown);
        d.key(&Key::Named(NamedKey::ArrowDown), None, false, true, false);
        assert_eq!(d.name.text, "\"a.csv\" \"b.txt\"");
        assert_eq!(d.accept(), Outcome::Chosen(vec![t.0.join("a.csv"), t.0.join("b.txt")]));
    }

    #[test]
    fn save_adds_the_extension_and_asks_before_replacing() {
        let t = Tmp::new("save");
        let mut d = FileDialog::new(Mode::Save, "Save", Some(&t.0), vec![Filter::new("CSV", "*.csv")], "list.csv");
        // The name without its extension is selected: typing replaces it.
        type_text(&mut d, "new");
        assert_eq!(d.name.text, "new.csv");
        d.name = TextEdit::new("fresh");
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Chosen(vec![t.0.join("fresh.csv")]));
        d.name = TextEdit::new("a");
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Redraw);
        assert!(d.replace.is_some(), "asks");
        assert_eq!(press_key(&mut d, NamedKey::Escape), Outcome::Redraw);
        assert!(d.replace.is_none());
        press_key(&mut d, NamedKey::Enter);
        assert_eq!(press_key(&mut d, NamedKey::Enter), Outcome::Chosen(vec![t.0.join("a.csv")]));
        // An empty name says so.
        d.name.clear();
        press_key(&mut d, NamedKey::Enter);
        assert!(d.error.is_some());
    }

    #[test]
    fn folder_mode_chooses_the_selected_or_the_shown_folder() {
        let t = Tmp::new("folder");
        let mut d = FileDialog::new(Mode::Folder, "Folder", Some(&t.0), vec![], "");
        assert_eq!(d.accept(), Outcome::Chosen(vec![t.0.clone()]));
        press_key(&mut d, NamedKey::ArrowDown);
        assert_eq!(d.name.text, "sub");
        assert_eq!(d.accept(), Outcome::Chosen(vec![t.0.join("sub")]));
        // The path box: a folder typed and Enter.
        d.focus = Focus::Path;
        d.path = TextEdit::new(&t.0.join("sub").display().to_string());
        press_key(&mut d, NamedKey::Enter);
        assert_eq!(d.dir(), t.0.join("sub"));
    }

    /// Draws the three modes, light and dark, into target/screens (look at them).
    #[test]
    #[ignore]
    fn screenshots() {
        let t = Tmp::new("shots");
        for i in 0..40 {
            std::fs::write(t.0.join(format!("file {i:02}.csv")), vec![0u8; i * 900]).unwrap();
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/screens");
        std::fs::create_dir_all(&out).unwrap();
        let Ok(mut g) = Gfx::new() else { return };
        for (name, mode, dark) in [
            ("files-open-light", Mode::Open { multi: true }, false),
            ("files-save-dark", Mode::Save, true),
            ("files-folder-dark", Mode::Folder, true),
        ] {
            let s = 1.25;
            g.resize((1000.0 * s) as u32, (680.0 * s) as u32);
            let pal = Palette::new(dark, None);
            g.clear(if dark { Color::rgb(0x202020) } else { Color::rgb(0xFAFAFA) });
            let mut d = FileDialog::new(mode, "Choose", Some(&t.0), vec![Filter::new("CSV files", "*.csv"), Filter::all()], "list.csv");
            d.key(&Key::Named(NamedKey::ArrowDown), None, false, false, false);
            d.key(&Key::Named(NamedKey::ArrowDown), None, false, false, false);
            let full = Rect::new(0.0, 0.0, g.width(), g.height());
            d.draw(&mut g, full, &pal, s);
            g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
        }
    }
}
