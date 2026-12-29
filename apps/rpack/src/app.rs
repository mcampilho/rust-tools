//! The window's state without the window: where the browser is (the
//! drives, a folder on disk, or inside an archive), the rows, the selection,
//! where to extract, and the work running.

use crate::archive::{Codec, Entry, Kind, Listing, Meter};
use crate::create::{Kind as NewKind, Spec};
use crate::extract::{Job, Overwrite};
use crate::tree::Tree;
use rt_scan::volumes::Volume;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Col {
    Name,
    Size,
    /// Archive: the size inside it.
    Packed,
    Modified,
    /// Archive: the compression method.
    Method,
    /// Disk: the kind of file.
    Type,
    /// Drives: the free space and the file system.
    Free,
    FileSystem,
    Created,
    /// Archive: when it was last read.
    Accessed,
    /// Archive: the Unix permissions, as `drwxr-xr-x`.
    Mode,
    User,
    Group,
    Uid,
    Gid,
    /// Archive: where a symbolic link points; and a hard link.
    Symlink,
    HardLink,
    /// Archive: what the format says besides (7-Zip's "Characteristics").
    Attrs,
    /// A zip entry's comment; on disk, the line of `descript.ion`.
    Comment,
    DevMajor,
    DevMinor,
    /// How many folders and files are inside a folder.
    Folders,
    Files,
}

impl Col {
    /// The columns the user can show or hide, in the order of View › Columns (`Command::Column(i)`).
    pub const CHOICES: [Col; 20] = [
        Col::Size,
        Col::Packed,
        Col::Modified,
        Col::Created,
        Col::Accessed,
        Col::Method,
        Col::Type,
        Col::Mode,
        Col::User,
        Col::Group,
        Col::Uid,
        Col::Gid,
        Col::Symlink,
        Col::HardLink,
        Col::Attrs,
        Col::Comment,
        Col::DevMajor,
        Col::DevMinor,
        Col::Folders,
        Col::Files,
    ];

    /// Inside an archive, left to right.
    pub const IN_ARCHIVE: [Col; 19] = [
        Col::Size,
        Col::Packed,
        Col::Modified,
        Col::Created,
        Col::Accessed,
        Col::Method,
        Col::Mode,
        Col::User,
        Col::Group,
        Col::Uid,
        Col::Gid,
        Col::Symlink,
        Col::HardLink,
        Col::Attrs,
        Col::Comment,
        Col::DevMajor,
        Col::DevMinor,
        Col::Folders,
        Col::Files,
    ];
    /// In a folder on disk, left to right.
    pub const IN_FOLDER: [Col; 7] = [Col::Size, Col::Modified, Col::Created, Col::Type, Col::Comment, Col::Folders, Col::Files];
    /// What is shown until the user chooses.
    pub const ARCHIVE_DEFAULT: [Col; 4] = [Col::Size, Col::Packed, Col::Modified, Col::Method];
    pub const FOLDER_DEFAULT: [Col; 3] = [Col::Size, Col::Modified, Col::Type];

    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Col::Name => "name",
            Col::Size => "size",
            Col::Packed => "packed",
            Col::Modified => "modified",
            Col::Method => "method",
            Col::Type => "type",
            Col::Free => "free",
            Col::FileSystem => "fs",
            Col::Created => "created",
            Col::Accessed => "accessed",
            Col::Mode => "mode",
            Col::User => "user",
            Col::Group => "group",
            Col::Uid => "uid",
            Col::Gid => "gid",
            Col::Symlink => "symlink",
            Col::HardLink => "hardlink",
            Col::Attrs => "attrs",
            Col::Comment => "comment",
            Col::DevMajor => "devmajor",
            Col::DevMinor => "devminor",
            Col::Folders => "folders",
            Col::Files => "files",
        }
    }

    pub fn from_key(k: &str) -> Option<Col> {
        Col::CHOICES.into_iter().find(|c| c.key() == k)
    }
}

/// The columns the user chose, one list for archives and one for folders on disk (`None`: not
/// chosen yet, so the default and, in an archive, those the archive has data for).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    pub archive: Option<Vec<Col>>,
    pub folder: Option<Vec<Col>>,
}

impl Columns {
    /// `size,modified,…` as kept in the settings (`-` for none at all).
    pub fn to_text(list: &Option<Vec<Col>>) -> Option<String> {
        list.as_ref().map(|l| if l.is_empty() { "-".to_string() } else { l.iter().map(|c| c.key()).collect::<Vec<_>>().join(",") })
    }

    pub fn from_text(text: Option<&str>) -> Option<Vec<Col>> {
        let t = text?.trim();
        (!t.is_empty()).then(|| t.split(',').filter_map(|k| Col::from_key(k.trim())).collect())
    }
}
/// Where the browser is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The drives (This PC).
    Drives,
    /// A folder on disk.
    Folder(PathBuf),
    /// Inside the archive open (`App::opened`).
    Archive,
}

/// A file, folder or drive on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskItem {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub mtime: i64,
    /// When it was created (0: unknown).
    pub ctime: i64,
    /// Its line in the folder's descript.ion.
    pub comment: String,
    /// For a folder: what is inside, counted in the background (None: not counted yet).
    pub folders: Option<u64>,
    pub files: Option<u64>,
    /// For a drive: its label, file system and space.
    pub volume: Option<Volume>,
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Back to the folder above.
    Up,
    /// Archive: a folder (node of the tree).
    Dir(usize),
    /// Archive: an entry that is not a folder.
    File(usize),
    /// Disk: a drive, folder or file (index into `App::disk`).
    Disk(usize),
}

/// A place on the path shown above the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crumb {
    Drives,
    Folder(PathBuf),
    /// A folder of the archive (node of its tree; 0 is the archive itself).
    Node(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Opening,
    Extracting,
    Testing,
    Hashing,
    Creating,
}

/// A line of text being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    /// Where typing goes (a char index), and whether all of it is selected
    /// (typing replaces it).
    pub caret: usize,
    pub all: bool,
}

impl Field {
    pub fn new(text: String) -> Field {
        Field { caret: text.chars().count(), all: true, text }
    }

    pub fn type_text(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.clear_selected();
        let at = self.byte_at(self.caret);
        self.text.insert_str(at, &s);
        self.caret += s.chars().count();
    }

    fn clear_selected(&mut self) -> bool {
        let all = std::mem::take(&mut self.all);
        if all {
            self.text.clear();
            self.caret = 0;
        }
        all
    }

    /// Backspace (`forward` false) or Delete.
    pub fn delete(&mut self, forward: bool) {
        if self.clear_selected() {
            return;
        }
        if !forward {
            if self.caret == 0 {
                return;
            }
            self.caret -= 1;
        }
        let (a, b) = (self.byte_at(self.caret), self.byte_at(self.caret + 1));
        self.text.replace_range(a..b, "");
    }

    pub fn move_caret(&mut self, delta: isize, to_end: bool) {
        let n = self.text.chars().count();
        self.all = false;
        self.caret = match to_end {
            true if delta < 0 => 0,
            true => n,
            false => self.caret.saturating_add_signed(delta).min(n),
        };
    }

    fn byte_at(&self, chars: usize) -> usize {
        self.text.char_indices().nth(chars).map_or(self.text.len(), |(i, _)| i)
    }
}

/// The question for an archive's password, over the window.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The archive's file name.
    pub name: String,
    /// The one given before did not open it.
    pub wrong: bool,
    pub password: Field,
    /// Shown as it is typed, and not as dots.
    pub show: bool,
}

/// The "Add to archive" form: what to put in, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddForm {
    pub paths: Vec<PathBuf>,
    /// The folder the archive goes to.
    pub dir: PathBuf,
    /// The archive's file name, as typed.
    pub name: Field,
    /// The password (empty: none), whether it shows, and whether typing goes there.
    pub password: Field,
    pub show: bool,
    pub in_password: bool,
    pub spec: Spec,
    /// Each path into an archive of its own, named after it.
    pub each: bool,
}

impl AddForm {
    pub fn new(paths: Vec<PathBuf>, dir: PathBuf, spec: Spec) -> AddForm {
        let mut spec = spec;
        // One kind of archive holds one file only.
        if spec.kind.needs_one_file() && !one_file(&paths) {
            spec.kind = NewKind::SevenZ;
        }
        let (name, password) = (Field::default(), Field::default());
        let mut f = AddForm { paths, dir, name, password, show: false, in_password: false, spec, each: false };
        f.name = Field::new(f.free_name(&crate::create::suggested_name(&f.paths, f.spec.kind)));
        f
    }

    /// `name`, or a free name like it in the folder: never a file already
    /// there (one of those being put in, perhaps).
    fn free_name(&self, name: &str) -> String {
        free_path(&self.dir.join(name)).file_name().map_or(name.to_string(), |n| n.to_string_lossy().into_owned())
    }

    pub fn one_file(&self) -> bool {
        one_file(&self.paths)
    }

    /// Changes the kind of archive; the name's extension follows.
    pub fn set_kind(&mut self, kind: NewKind) {
        if kind.needs_one_file() && !self.one_file() {
            return;
        }
        let old = format!(".{}", self.spec.kind.ext());
        let stem = self.name.text.strip_suffix(&old).unwrap_or(&self.name.text).to_string();
        self.spec.kind = kind;
        let all = self.name.all;
        self.name = Field { all, ..Field::new(self.free_name(&format!("{stem}.{}", kind.ext()))) };
    }

    /// The line being typed in.
    pub fn field(&mut self) -> &mut Field {
        if self.in_password && self.spec.kind.has_password() {
            &mut self.password
        } else {
            &mut self.name
        }
    }

    /// What was typed there: a file name takes less than a password.
    pub fn type_text(&mut self, s: &str) {
        if self.in_password && self.spec.kind.has_password() {
            self.password.type_text(s);
        } else {
            let s: String = s.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
            self.name.type_text(&s);
        }
    }

    /// What to make, with the password.
    pub fn spec(&self) -> Spec {
        Spec { password: self.password.text.clone(), ..self.spec.clone() }
    }

    /// Where the archive (or, for each path, its archive) goes.
    pub fn targets(&self) -> Vec<(Vec<PathBuf>, PathBuf)> {
        if self.each && self.paths.len() > 1 {
            self.paths
                .iter()
                .map(|p| {
                    let dir = p.parent().map(Path::to_path_buf).unwrap_or_else(|| self.dir.clone());
                    let name = crate::create::suggested_name(std::slice::from_ref(p), self.spec.kind);
                    (vec![p.clone()], free_path(&dir.join(name)))
                })
                .collect()
        } else {
            vec![(self.paths.clone(), self.dir.join(self.name.text.trim()))]
        }
    }

    /// Whether it can be made as it is.
    pub fn ready(&self) -> bool {
        let name = self.name.text.trim();
        let into_itself = !self.each && self.paths.contains(&self.dir.join(name));
        !self.paths.is_empty()
            && (self.each && self.paths.len() > 1 || !name.is_empty() && name != "." && name != ".." && !into_itself)
            && (!self.spec.kind.needs_one_file() || self.one_file())
    }
}

/// Whether `paths` is one file (not a folder).
fn one_file(paths: &[PathBuf]) -> bool {
    matches!(paths, [p] if p.is_file())
}

/// `p`, or a free name beside it: `name (2).7z`.
pub fn free_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The whole extension (`.tar.gz`) stays at the end.
    let (stem, ext) = match name.find('.').filter(|&i| i > 0) {
        Some(i) => (name[..i].to_string(), name[i..].to_string()),
        None => (name.clone(), String::new()),
    };
    (2..).map(|n| p.with_file_name(format!("{stem} ({n}){ext}"))).find(|q| !q.exists()).unwrap_or_else(|| p.to_path_buf())
}

/// Work running on a background thread.
#[derive(Debug)]
pub struct Busy {
    pub task: Task,
    pub meter: Arc<Meter>,
    pub started: Instant,
    /// What the meter's count goes up to: bytes of the archive read
    /// (`by_read`) or of the contents done; 0 when unknown.
    pub total: u64,
    pub by_read: bool,
    /// What it works on: the archive, or the first file.
    pub path: PathBuf,
    /// How many archives or files, when more than one.
    pub count: usize,
}

impl Busy {
    /// How far it got, from 0 to 1, when the total is known.
    pub fn fraction(&self) -> Option<f32> {
        use std::sync::atomic::Ordering::Relaxed;
        let at = if self.by_read { self.meter.read.load(Relaxed) } else { self.meter.done.load(Relaxed) };
        let total = self.total();
        (total > 0).then(|| (at as f64 / total as f64).min(1.0) as f32)
    }

    /// The total, known from the start or learnt by the work.
    pub fn total(&self) -> u64 {
        self.total.max(self.meter.total.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// An archive that is open.
#[derive(Clone, Debug)]
pub struct Opened {
    pub path: PathBuf,
    pub listing: Listing,
    pub tree: Tree,
}

#[derive(Debug)]
pub struct App {
    pub place: Place,
    /// The drives, files and folders of the place on disk.
    pub disk: Vec<DiskItem>,
    /// Why the folder could not be read.
    pub disk_error: Option<String>,
    pub opened: Option<Opened>,
    /// The folder of the archive shown (a node of the tree).
    pub folder: usize,
    pub rows: Vec<Row>,
    /// One per row.
    pub selected: Vec<bool>,
    /// The row the keyboard is on, and where a Shift selection starts.
    pub cursor: Option<usize>,
    pub anchor: Option<usize>,
    pub scroll: usize,
    /// Rows that fit in the list (set by the window).
    pub page: usize,
    pub sort: Col,
    pub descending: bool,
    /// Where to extract, when chosen; otherwise beside the archive.
    pub dest: Option<PathBuf>,
    pub overwrite: Overwrite,
    /// Open the folder in the file manager after extracting.
    pub open_after: bool,
    pub busy: Option<Busy>,
    /// A line for the status bar (what the last action did).
    pub note: Option<String>,
    /// The "Add to archive" form, when open.
    pub add: Option<AddForm>,
    /// The question for a password, when open.
    pub ask: Option<Ask>,
    /// How archives are made, as last chosen.
    pub spec: Spec,
    /// The columns chosen.
    pub columns: Columns,
    /// The widths the user gave the columns of the list.
    pub widths: rt_ui::columns::Widths,
}

impl Default for App {
    fn default() -> App {
        App::new()
    }
}

/// The extensions of everything rpack opens.
pub fn archive_extensions() -> Vec<&'static str> {
    let mut exts: Vec<&str> = crate::archive::EXTENSIONS.to_vec();
    for c in Codec::ALL {
        let (single, tars) = c.extensions();
        exts.extend(single);
        exts.extend(tars);
    }
    exts
}

/// Whether a file name looks like an archive rpack opens (to offer
/// extracting it from the browser; opening still goes by the contents).
pub fn looks_like_archive(name: &str) -> bool {
    let lower = name.to_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else { return false };
    archive_extensions().contains(&ext)
}

impl App {
    pub fn new() -> App {
        App {
            place: Place::Drives,
            disk: Vec::new(),
            disk_error: None,
            opened: None,
            folder: 0,
            rows: Vec::new(),
            selected: Vec::new(),
            cursor: None,
            anchor: None,
            scroll: 0,
            page: 20,
            sort: Col::Name,
            descending: false,
            dest: None,
            overwrite: Overwrite::default(),
            open_after: true,
            busy: None,
            note: None,
            add: None,
            ask: None,
            spec: Spec::default(),
            columns: Columns::default(),
            widths: rt_ui::columns::Widths::default(),
        }
    }

    pub fn in_archive(&self) -> bool {
        self.place == Place::Archive && self.opened.is_some()
    }

    // ------------------------------------------------------------ disk

    /// Shows the drives.
    pub fn show_drives(&mut self, volumes: Vec<Volume>, select: Option<&Path>) {
        self.close_archive();
        self.place = Place::Drives;
        self.disk_error = None;
        self.disk = volumes
            .into_iter()
            .map(|v| DiskItem {
                name: drive_name(&v),
                path: v.path.clone(),
                dir: true,
                size: v.total,
                volume: Some(v),
                ..DiskItem::default()
            })
            .collect();
        self.after_move(select);
    }

    /// Shows a folder on disk; the row of `select` (a file or folder in it)
    /// is selected. Err: why it cannot be read (nothing changes).
    pub fn show_folder(&mut self, dir: &Path, select: Option<&Path>) -> Result<(), String> {
        let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
        let mut items = Vec::new();
        let comments = read_descriptions(dir);
        for e in rd.flatten() {
            let path = e.path();
            // Links to folders are followed, as the file manager does.
            let Ok(m) = std::fs::metadata(&path).or_else(|_| e.metadata()) else { continue };
            items.push(DiskItem {
                name: e.file_name().to_string_lossy().into_owned(),
                path,
                dir: m.is_dir(),
                size: if m.is_dir() { 0 } else { m.len() },
                mtime: m.modified().map_or(0, crate::archive::unix_secs),
                ctime: m.created().map_or(0, crate::archive::unix_secs),
                comment: comments.get(&e.file_name().to_string_lossy().to_lowercase()).cloned().unwrap_or_default(),
                ..DiskItem::default()
            });
        }
        self.close_archive();
        self.place = Place::Folder(dir.to_path_buf());
        self.disk = items;
        self.disk_error = None;
        if self.sort != Col::Name && !Col::IN_FOLDER.contains(&self.sort) {
            self.sort = Col::Name;
            self.descending = false;
        }
        self.after_move(select);
        Ok(())
    }

    /// Keeps the counts of folders and files found for folders shown.
    pub fn set_counts(&mut self, counts: &[(PathBuf, u64, u64)]) {
        for (p, folders, files) in counts {
            if let Some(d) = self.disk.iter_mut().find(|d| &d.path == p) {
                d.folders = Some(*folders);
                d.files = Some(*files);
            }
        }
        if matches!(self.sort, Col::Folders | Col::Files) {
            self.rebuild();
        }
    }

    /// The folder on disk shown, or that holds the archive open.
    pub fn disk_folder(&self) -> Option<PathBuf> {
        match &self.place {
            Place::Folder(d) => Some(d.clone()),
            Place::Archive => self.opened.as_ref().and_then(|o| o.path.parent().map(Path::to_path_buf)),
            Place::Drives => None,
        }
    }

    fn after_move(&mut self, select: Option<&Path>) {
        self.rebuild();
        let at = select.and_then(|s| self.rows.iter().position(|r| matches!(r, Row::Disk(i) if self.disk[*i].path == s)));
        self.cursor = at.or((!self.rows.is_empty()).then_some(0));
        self.anchor = self.cursor;
        self.scroll = 0;
        if let Some(c) = self.cursor {
            self.selected[c] = at.is_some();
            self.keep_visible(c);
        }
    }

    /// The paths of the disk rows selected (or of the cursor's, when none
    /// is selected).
    pub fn disk_chosen(&self) -> Vec<PathBuf> {
        let mut rows = self.chosen();
        if rows.is_empty() {
            rows.extend(self.cursor.and_then(|c| self.rows.get(c).copied()).filter(|r| *r != Row::Up));
        }
        rows.into_iter()
            .filter_map(|r| match r {
                Row::Disk(i) => Some(self.disk[i].path.clone()),
                _ => None,
            })
            .collect()
    }

    /// The archives among the disk rows selected (by their names).
    pub fn chosen_archives(&self) -> Vec<PathBuf> {
        self.chosen()
            .into_iter()
            .filter_map(|r| match r {
                Row::Disk(i) if !self.disk[i].dir && looks_like_archive(&self.disk[i].name) => Some(self.disk[i].path.clone()),
                _ => None,
            })
            .collect()
    }

    // ------------------------------------------------------------ archive

    /// Shows an archive just listed, from its root.
    pub fn set_opened(&mut self, path: PathBuf, listing: Listing) {
        let tree = Tree::build(&listing.entries);
        self.opened = Some(Opened { path, listing, tree });
        self.place = Place::Archive;
        self.dest = None;
        self.note = None;
        if self.sort != Col::Name && !Col::IN_ARCHIVE.contains(&self.sort) {
            self.sort = Col::Name;
            self.descending = false;
        }
        self.folder = 0;
        self.enter(0);
    }

    fn close_archive(&mut self) {
        self.opened = None;
        self.dest = None;
        self.folder = 0;
    }

    /// Shows folder `n` of the archive.
    pub fn enter(&mut self, n: usize) {
        let came_from = self.folder;
        self.folder = n;
        self.rebuild();
        // Back up a level: the folder left is selected.
        let back = self.rows.iter().position(|r| *r == Row::Dir(came_from)).filter(|_| came_from != n);
        self.cursor = back.or((!self.rows.is_empty()).then_some(0));
        self.anchor = self.cursor;
        self.scroll = 0;
        if let Some(c) = self.cursor {
            self.selected[c] = back.is_some();
            self.keep_visible(c);
        }
    }

    /// Where "up" goes: a folder of the archive, the folder on disk (from
    /// the archive's root, or from a folder), or the drives.
    pub fn up_target(&self) -> Option<(Crumb, Option<PathBuf>)> {
        match &self.place {
            Place::Archive => {
                let o = self.opened.as_ref()?;
                if self.folder != 0 {
                    Some((Crumb::Node(o.tree.nodes[self.folder].parent), None))
                } else {
                    let dir = o.path.parent()?.to_path_buf();
                    Some((Crumb::Folder(dir), Some(o.path.clone())))
                }
            }
            Place::Folder(d) => match d.parent() {
                Some(p) => Some((Crumb::Folder(p.to_path_buf()), Some(d.clone()))),
                None => Some((Crumb::Drives, Some(d.clone()))),
            },
            Place::Drives => None,
        }
    }

    /// The rows of the place shown, sorted; folders first.
    pub fn rebuild(&mut self) {
        let mut dirs: Vec<Row>;
        let mut files: Vec<Row>;
        match (&self.place, &self.opened) {
            (Place::Archive, Some(o)) => {
                let node = &o.tree.nodes[self.folder];
                dirs = node.dirs.iter().map(|&d| Row::Dir(d)).collect();
                files = node.files.iter().map(|&f| Row::File(f)).collect();
            }
            _ => {
                dirs = (0..self.disk.len()).filter(|&i| self.disk[i].dir).map(Row::Disk).collect();
                files = (0..self.disk.len()).filter(|&i| !self.disk[i].dir).map(Row::Disk).collect();
            }
        }
        let cmp = |a: &Row, b: &Row| {
            let o = self.sort_key(*a).cmp(&self.sort_key(*b)).then_with(|| self.name_key(*a).cmp(&self.name_key(*b)));
            if self.descending {
                o.reverse()
            } else {
                o
            }
        };
        // Drives keep the system's order unless sorted otherwise.
        if !(self.place == Place::Drives && self.sort == Col::Name && !self.descending) {
            dirs.sort_by(cmp);
        }
        files.sort_by(cmp);
        let mut rows = Vec::with_capacity(dirs.len() + files.len() + 1);
        if self.place != Place::Drives {
            rows.push(Row::Up);
        }
        rows.extend(dirs);
        rows.extend(files);
        self.rows = rows;
        self.selected = vec![false; self.rows.len()];
        self.cursor = self.cursor.filter(|&c| c < self.rows.len());
    }

    /// Sorts by `col`; the same column again turns the order around.
    pub fn sort_by(&mut self, col: Col) {
        if self.sort == col {
            self.descending = !self.descending;
        } else {
            self.sort = col;
            // Sizes and dates: the largest and newest first.
            self.descending = matches!(
                col,
                Col::Size | Col::Packed | Col::Modified | Col::Free | Col::Created | Col::Accessed | Col::Folders | Col::Files
            );
        }
        let chosen: Vec<Row> = self.rows.iter().zip(&self.selected).filter(|(_, s)| **s).map(|(r, _)| *r).collect();
        let cursor = self.cursor.and_then(|c| self.rows.get(c).copied());
        self.rebuild();
        for (i, r) in self.rows.iter().enumerate() {
            self.selected[i] = chosen.contains(r);
        }
        self.cursor = cursor.and_then(|c| self.rows.iter().position(|r| *r == c));
    }

    fn name_key(&self, r: Row) -> String {
        match (r, &self.opened) {
            (Row::Dir(n), Some(o)) => o.tree.nodes[n].name.to_lowercase(),
            (Row::File(e), Some(o)) => o.listing.entries[e].name().to_lowercase(),
            (Row::Disk(i), _) => self.disk[i].name.to_lowercase(),
            _ => String::new(),
        }
    }

    fn sort_key(&self, r: Row) -> Key {
        let text = |s: &str| Key::Text(s.to_lowercase());
        let num = |n: i128| Key::Num(n);
        match (r, &self.opened) {
            (Row::Dir(n), Some(o)) => {
                let n = &o.tree.nodes[n];
                match self.sort {
                    Col::Size => num(n.size as i128),
                    Col::Packed => num(n.packed.map_or(-1, |p| p as i128)),
                    Col::Modified => num(n.mtime as i128),
                    Col::Folders => num(n.folders as i128),
                    Col::Files => num(n.count as i128),
                    Col::Name => text(&n.name),
                    c => n.entry.map_or(Key::Num(-1), |e| entry_key(c, &o.listing.entries[e])),
                }
            }
            (Row::File(e), Some(o)) => {
                let e = &o.listing.entries[e];
                match self.sort {
                    Col::Size => num(e.size.unwrap_or(0) as i128),
                    Col::Packed => num(e.packed.map_or(-1, |p| p as i128)),
                    Col::Modified => num(e.mtime as i128),
                    Col::Method => text(&e.method),
                    Col::Name => text(e.name()),
                    c => entry_key(c, e),
                }
            }
            (Row::Disk(i), _) => {
                let d = &self.disk[i];
                match self.sort {
                    Col::Size => num(d.size as i128),
                    Col::Modified => num(d.mtime as i128),
                    Col::Created => num(d.ctime as i128),
                    Col::Comment => text(&d.comment),
                    Col::Folders => num(d.folders.map_or(-1, |n| n as i128)),
                    Col::Files => num(d.files.map_or(-1, |n| n as i128)),
                    Col::Type => text(d.name.rsplit_once('.').map_or("", |(_, e)| e)),
                    Col::Free => num(d.volume.as_ref().map_or(0, |v| v.free) as i128),
                    Col::FileSystem => text(d.volume.as_ref().map_or("", |v| v.fs.as_str())),
                    _ => text(&d.name),
                }
            }
            _ => Key::Num(0),
        }
    }

    /// The columns shown in the place, left to right (the name is always there). Not chosen yet:
    /// today's, and in an archive those it has data for (a tar's owners, a zip's comments...).
    pub fn visible_columns(&self) -> Vec<Col> {
        match (&self.place, &self.opened) {
            (Place::Archive, Some(o)) => {
                let chosen = self.columns.archive.clone().unwrap_or_else(|| {
                    let mut v = Col::ARCHIVE_DEFAULT.to_vec();
                    let extra: Vec<Col> = Col::IN_ARCHIVE.into_iter().filter(|c| !v.contains(c) && has_data(*c, o)).collect();
                    v.extend(extra);
                    v
                });
                Col::IN_ARCHIVE.into_iter().filter(|c| chosen.contains(c)).collect()
            }
            (Place::Folder(_), _) => {
                let chosen = self.columns.folder.clone().unwrap_or_else(|| Col::FOLDER_DEFAULT.to_vec());
                Col::IN_FOLDER.into_iter().filter(|c| chosen.contains(c)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether `c` can be shown here at all.
    pub fn column_applies(&self, c: Col) -> bool {
        match &self.place {
            Place::Archive => Col::IN_ARCHIVE.contains(&c),
            Place::Folder(_) => Col::IN_FOLDER.contains(&c),
            Place::Drives => false,
        }
    }

    /// Shows or hides a column; the choice is kept for archives or for folders.
    pub fn toggle_column(&mut self, c: Col) {
        if !self.column_applies(c) {
            return;
        }
        let mut now = self.visible_columns();
        match now.iter().position(|x| *x == c) {
            Some(i) => {
                now.remove(i);
            }
            None => now.push(c),
        }
        if self.in_archive() {
            self.columns.archive = Some(now);
        } else {
            self.columns.folder = Some(now);
        }
        // A column that is gone cannot sort.
        if self.sort == c {
            self.sort = Col::Name;
            self.descending = false;
            self.rebuild();
        }
    }

    /// The archive entry a row stands for (a folder's own entry, when the archive keeps one).
    pub fn entry_of(&self, r: Row) -> Option<&Entry> {
        let o = self.opened.as_ref()?;
        match r {
            Row::File(e) => o.listing.entries.get(e),
            Row::Dir(n) => o.tree.nodes[n].entry.and_then(|e| o.listing.entries.get(e)),
            _ => None,
        }
    }
    // ------------------------------------------------------------ selection

    /// A click on row `i`, with Ctrl (add or take away) or Shift (a range).
    pub fn click(&mut self, i: usize, ctrl: bool, shift: bool) {
        if i >= self.rows.len() {
            return;
        }
        if shift {
            let a = self.anchor.unwrap_or(i);
            if !ctrl {
                self.selected.iter_mut().for_each(|s| *s = false);
            }
            for s in &mut self.selected[a.min(i)..=a.max(i)] {
                *s = true;
            }
        } else if ctrl {
            self.selected[i] = !self.selected[i];
            self.anchor = Some(i);
        } else {
            self.selected.iter_mut().for_each(|s| *s = false);
            self.selected[i] = true;
            self.anchor = Some(i);
        }
        // The row "up" is never part of a selection.
        if self.rows[0] == Row::Up {
            self.selected[0] = false;
        }
        self.cursor = Some(i);
    }

    pub fn select_all(&mut self) {
        for (s, r) in self.selected.iter_mut().zip(&self.rows) {
            *s = *r != Row::Up;
        }
    }

    /// The keyboard moves the cursor by `delta` rows (Shift keeps a range).
    pub fn move_cursor(&mut self, delta: isize, shift: bool) {
        if self.rows.is_empty() {
            return;
        }
        let at = self.cursor.map_or(0, |c| (c as isize + delta).clamp(0, self.rows.len() as isize - 1) as usize);
        self.click(at, false, shift);
        self.keep_visible(at);
    }

    pub fn keep_visible(&mut self, i: usize) {
        let page = self.page.max(1);
        if i < self.scroll {
            self.scroll = i;
        } else if i >= self.scroll + page {
            self.scroll = i + 1 - page;
        }
    }

    pub fn scroll_by(&mut self, rows: isize) {
        let max = self.rows.len().saturating_sub(self.page.max(1));
        self.scroll = (self.scroll as isize + rows).clamp(0, max as isize) as usize;
    }

    /// The rows selected (never "up").
    pub fn chosen(&self) -> Vec<Row> {
        self.rows.iter().zip(&self.selected).filter(|(r, s)| **s && **r != Row::Up).map(|(r, _)| *r).collect()
    }

    // ------------------------------------------------------------ extracting

    /// The archive's name without its extensions: `photos.tar.gz` → `photos`.
    pub fn stem(path: &Path) -> String {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut exts = archive_extensions();
        exts.extend(["docx", "xlsx", "pptx", "odt", "ods"]);
        let mut stem = name.as_str();
        // `.tar.gz`: both go.
        for _ in 0..2 {
            let lower = stem.to_lowercase();
            if let Some(e) = exts.iter().find(|e| lower.ends_with(&format!(".{e}")) && lower.len() > e.len() + 1) {
                stem = &stem[..stem.len() - e.len() - 1];
            }
        }
        // A volume of a rar set: `photos.part1`.
        if name.to_lowercase().ends_with(".rar") {
            if let Some((s, part)) = stem.rsplit_once('.') {
                let number =
                    part.to_lowercase().strip_prefix("part").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if number && !s.is_empty() {
                    stem = s;
                }
            }
        }
        if stem != name {
            return stem.to_string();
        }
        // An extension of its own (a renamed archive): it goes too, unless
        // nothing would be left.
        match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => format!("{name} (files)"),
        }
    }

    /// Where extracting goes when no folder was chosen: beside the archive,
    /// in a folder named after it, unless the archive brings its own folder
    /// (or is one file).
    pub fn default_dest(&self) -> Option<PathBuf> {
        let o = self.opened.as_ref()?;
        Some(dest_for(&o.path, &o.tree))
    }

    pub fn dest(&self) -> Option<PathBuf> {
        self.dest.clone().or_else(|| self.default_dest())
    }

    /// The archive's entries chosen: the rows selected, with everything in
    /// the folders selected; None when nothing is selected (all of it).
    pub fn wanted(&self) -> Option<Vec<bool>> {
        let o = self.opened.as_ref()?;
        let chosen = self.chosen();
        if chosen.is_empty() {
            return None;
        }
        let mut wanted = vec![false; o.listing.entries.len()];
        for r in chosen {
            match r {
                Row::Dir(n) => o.tree.mark_below(n, &mut wanted),
                Row::File(e) => wanted[e] = true,
                _ => {}
            }
        }
        Some(wanted)
    }

    /// What extracting does now: the rows selected, from the folder shown;
    /// with none selected, the whole archive.
    pub fn job(&self, dest: PathBuf) -> Option<Job> {
        let o = self.opened.as_ref()?;
        Some(match self.wanted() {
            None => Job { dest, wanted: None, strip: String::new(), overwrite: self.overwrite },
            Some(w) => Job { dest, wanted: Some(w), strip: o.tree.path(self.folder), overwrite: self.overwrite },
        })
    }

    /// The bytes a job will write, as far as known.
    pub fn job_size(&self, wanted: Option<&[bool]>) -> u64 {
        let Some(o) = &self.opened else { return 0 };
        o.listing.entries.iter().enumerate().filter(|(i, _)| wanted.is_none_or(|w| w[*i])).filter_map(|(_, e)| e.size).sum()
    }

    /// The entry of a file row.
    pub fn entry(&self, r: Row) -> Option<&Entry> {
        match r {
            Row::File(e) => self.opened.as_ref()?.listing.entries.get(e),
            _ => None,
        }
    }

    /// The places from the drives down to where the browser is, with their
    /// names (`drives` is the name of the drives).
    pub fn trail(&self, drives: &str) -> Vec<(Crumb, String)> {
        let mut out = vec![(Crumb::Drives, drives.to_string())];
        if let Some(dir) = self.disk_folder() {
            let mut parts: Vec<&Path> = dir.ancestors().collect();
            parts.reverse();
            for p in parts {
                let name = match p.file_name() {
                    Some(n) => n.to_string_lossy().into_owned(),
                    // A drive or a share: `C:`, `\\nas\share`, `/`.
                    None => {
                        let s = p.display().to_string();
                        let t = s.trim_end_matches(['\\', '/']);
                        if t.is_empty() {
                            s
                        } else {
                            t.to_string()
                        }
                    }
                };
                out.push((Crumb::Folder(p.to_path_buf()), name));
            }
        }
        if let (Place::Archive, Some(o)) = (&self.place, &self.opened) {
            let name = o.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            for n in o.tree.trail(self.folder) {
                out.push((Crumb::Node(n), if n == 0 { name.clone() } else { o.tree.nodes[n].name.clone() }));
            }
        }
        out
    }
}

/// Where an archive is extracted by default (see `App::default_dest`).
pub fn dest_for(archive: &Path, tree: &Tree) -> PathBuf {
    let beside = archive.parent().map(Path::to_path_buf).unwrap_or_default();
    if tree.single_top() {
        beside
    } else {
        beside.join(App::stem(archive))
    }
}

/// A drive as shown: `Data (D:)`, or the path alone.
fn drive_name(v: &Volume) -> String {
    let path = v.path.display().to_string();
    let short = path.trim_end_matches(['\\', '/']);
    let short = if short.is_empty() { path.as_str() } else { short };
    if v.label.is_empty() || cfg!(not(windows)) {
        short.to_string()
    } else {
        format!("{} ({short})", v.label)
    }
}

/// Drives for the tests that draw the pages.
#[cfg(test)]
pub fn tests_volumes() -> Vec<Volume> {
    vec![Volume { path: "C:\\".into(), label: "System".into(), fs: "NTFS".into(), total: 100 << 30, free: 10 << 30, remote: false }]
}

/// Whether some entry of the archive has what `c` shows.
fn has_data(c: Col, o: &Opened) -> bool {
    let any = |f: &dyn Fn(&Entry) -> bool| o.listing.entries.iter().any(f);
    match c {
        Col::Created => any(&|e| e.ctime > 0),
        Col::Accessed => any(&|e| e.atime > 0),
        Col::Mode => any(&|e| e.mode.is_some()),
        Col::User => any(&|e| !e.user.is_empty()),
        Col::Group => any(&|e| !e.group.is_empty()),
        Col::Uid => any(&|e| e.uid.is_some()),
        Col::Gid => any(&|e| e.gid.is_some()),
        Col::Symlink => any(&|e| e.kind == Kind::Link && !e.hard_link && e.link.is_some()),
        Col::HardLink => any(&|e| e.hard_link && e.link.is_some()),
        Col::Attrs => any(&|e| !e.attrs.is_empty()),
        Col::Comment => any(&|e| !e.comment.is_empty()),
        Col::DevMajor => any(&|e| e.dev_major.is_some()),
        Col::DevMinor => any(&|e| e.dev_minor.is_some()),
        Col::Folders | Col::Files => o.tree.nodes.len() > 1,
        _ => false,
    }
}

/// The value a column of an entry sorts by (the columns that are not the common ones).
fn entry_key(c: Col, e: &Entry) -> Key {
    let text = |s: &str| Key::Text(s.to_lowercase());
    let num = |n: i128| Key::Num(n);
    let opt = |n: Option<u64>| Key::Num(n.map_or(-1, |n| n as i128));
    match c {
        Col::Created => num(e.ctime as i128),
        Col::Accessed => num(e.atime as i128),
        Col::Mode => num(e.mode.map_or(-1, |m| (m & 0o7777) as i128)),
        Col::User => text(&e.user),
        Col::Group => text(&e.group),
        Col::Uid => opt(e.uid),
        Col::Gid => opt(e.gid),
        Col::Symlink => text(if e.hard_link { "" } else { e.link.as_deref().unwrap_or("") }),
        Col::HardLink => text(if e.hard_link { e.link.as_deref().unwrap_or("") } else { "" }),
        Col::Attrs => text(&e.attrs),
        Col::Comment => text(&e.comment),
        Col::DevMajor => opt(e.dev_major.map(u64::from)),
        Col::DevMinor => opt(e.dev_minor.map(u64::from)),
        Col::Method => text(&e.method),
        _ => text(e.name()),
    }
}

/// Unix permissions as `ls` writes them: `drwxr-xr-x`, `-rwsr-xr-x`, `lrwxrwxrwx`.
pub fn mode_string(kind: Kind, mode: u32) -> String {
    let mut s = String::with_capacity(10);
    s.push(match kind {
        Kind::Dir => 'd',
        Kind::Link => 'l',
        Kind::Other => '?',
        Kind::File => '-',
    });
    for (shift, special, set, unset) in [(6, 0o4000, 's', 'S'), (3, 0o2000, 's', 'S'), (0, 0o1000, 't', 'T')] {
        let bits = (mode >> shift) & 7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(match (bits & 1 != 0, mode & special != 0) {
            (true, true) => set,
            (false, true) => unset,
            (true, false) => 'x',
            (false, false) => '-',
        });
    }
    s
}

/// The lines of a folder's `descript.ion` (`name description`, the name in quotes when it has
/// spaces), by lower-case name: what Total Commander and 7-Zip show as the comment.
fn read_descriptions(dir: &Path) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(bytes) = std::fs::read(dir.join("descript.ion")) else { return out };
    if bytes.len() > 4 << 20 {
        return out;
    }
    let text = String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect());
    for line in text.lines() {
        let line = line.trim_start();
        let (name, rest) = match line.strip_prefix('"') {
            Some(q) => match q.split_once('"') {
                Some((n, r)) => (n, r),
                None => continue,
            },
            None => match line.split_once(char::is_whitespace) {
                Some((n, r)) => (n, r),
                None => continue,
            },
        };
        // A continuation of a long comment is stored as `\u{4}` and the second line: dropped.
        let comment = rest.trim().split('\u{4}').next().unwrap_or("").trim();
        if !comment.is_empty() {
            out.insert(name.to_lowercase(), comment.to_string());
        }
    }
    out
}

/// The value a column sorts by.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Num(i128),
    Text(String),
}

/// How many folders and files are inside `dir`, at any depth (links are not followed); stops early,
/// with what it has, when `stop` is set.
pub fn count_inside(dir: &Path, stop: &std::sync::atomic::AtomicBool) -> (u64, u64) {
    let (mut folders, mut files) = (0, 0);
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    folders += 1;
                    todo.push(e.path());
                }
                Ok(_) => files += 1,
                Err(_) => {}
            }
        }
    }
    (folders, files)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{Container, Format, Kind};

    #[test]
    fn modes_are_written_like_ls() {
        assert_eq!(mode_string(Kind::Dir, 0o755), "drwxr-xr-x");
        assert_eq!(mode_string(Kind::File, 0o4755), "-rwsr-xr-x");
        assert_eq!(mode_string(Kind::Link, 0o777), "lrwxrwxrwx");
        assert_eq!(mode_string(Kind::Dir, 0o1777), "drwxrwxrwt");
    }

    #[test]
    fn counts_folders_and_files_at_any_depth() {
        let d = std::env::temp_dir().join(format!("rpack-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("x.txt"), "x").unwrap();
        std::fs::write(d.join("a/b/y.txt"), "y").unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(count_inside(&d, &stop), (2, 2));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn listing(paths: &[(&str, u64)]) -> Listing {
        let entries = paths
            .iter()
            .map(|&(p, s)| Entry {
                path: p.trim_end_matches('/').into(),
                kind: if p.ends_with('/') { Kind::Dir } else { Kind::File },
                size: Some(s),
                packed: Some(s / 2),
                mtime: s as i64,
                method: "Deflate".into(),
                ..Entry::default()
            })
            .collect();
        Listing { format: Format { container: Container::Zip, codec: None }, entries, file_size: 100, comment: String::new() }
    }

    #[test]
    fn stems() {
        let s = |n: &str| App::stem(Path::new(n));
        assert_eq!(s("photos.zip"), "photos");
        assert_eq!(s("src-1.2.tar.gz"), "src-1.2");
        assert_eq!(s("a.TGZ"), "a");
        assert_eq!(s("notes.txt.xz"), "notes.txt");
        assert_eq!(s("data.bin"), "data");
        assert_eq!(s("photos.part01.rar"), "photos");
        assert_eq!(s("photos.part.rar"), "photos.part");
        assert_eq!(s("part1.rar"), "part1");
        assert_eq!(s("noext"), "noext (files)");
        assert_eq!(s(".zip"), ".zip (files)");
        assert!(
            looks_like_archive("a.TAR.GZ") && looks_like_archive("b.tzst") && !looks_like_archive("c.txt") && !looks_like_archive("zip")
        );
    }

    #[test]
    fn browse_select_and_jobs() {
        let mut app = App::new();
        app.set_opened(PathBuf::from("/x/a.zip"), listing(&[("b/", 0), ("b/c.txt", 30), ("b/d/e.txt", 5), ("z.txt", 100), ("a.txt", 1)]));
        assert_eq!(app.default_dest(), Some(PathBuf::from("/x/a")));
        // "Up" (to the folder of the archive), folders, then files by name.
        assert_eq!(app.rows, [Row::Up, Row::Dir(1), Row::File(4), Row::File(3)]);
        app.sort_by(Col::Size);
        assert_eq!(app.rows[2..], [Row::File(3), Row::File(4)]);
        // Nothing selected: everything.
        app.selected.iter_mut().for_each(|s| *s = false);
        let j = app.job(PathBuf::from("/out")).unwrap();
        assert_eq!(j.wanted, None);
        assert_eq!(app.job_size(None), 136);
        // Into b: "up", the folder d, the file c.txt.
        app.enter(1);
        assert_eq!(app.rows, [Row::Up, Row::Dir(2), Row::File(1)]);
        app.click(1, false, false);
        let j = app.job(PathBuf::from("/out")).unwrap();
        assert_eq!(j.wanted, Some(vec![false, false, true, false, false]));
        assert_eq!(j.strip, "b");
        app.click(0, false, true);
        assert_eq!(app.chosen(), [Row::Dir(2)]);
        app.select_all();
        assert_eq!(app.chosen().len(), 2);
        // Up: the folder left is selected; from the root, the folder on disk.
        assert_eq!(app.up_target(), Some((Crumb::Node(0), None)));
        app.enter(0);
        assert_eq!(app.cursor.map(|c| app.rows[c]), Some(Row::Dir(1)));
        assert_eq!(app.chosen(), [Row::Dir(1)]);
        assert_eq!(app.up_target(), Some((Crumb::Folder(PathBuf::from("/x")), Some(PathBuf::from("/x/a.zip")))));
        let names: Vec<String> = app.trail("PC").into_iter().map(|(_, n)| n).collect();
        assert_eq!(names.first().map(String::as_str), Some("PC"));
        assert_eq!(names.last().map(String::as_str), Some("a.zip"));
        // One folder at the top: extracted beside the archive.
        app.set_opened(PathBuf::from("/x/b.zip"), listing(&[("b/c.txt", 30), ("b/d.txt", 1)]));
        assert_eq!(app.default_dest(), Some(PathBuf::from("/x")));
    }

    #[test]
    fn folders_on_disk() {
        let d = crate::archive::tests::scratch("app-disk");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("b.zip"), b"PK\x05\x06").unwrap();
        std::fs::write(d.join("a.txt"), b"hello").unwrap();
        let mut app = App::new();
        app.show_folder(&d, Some(&d.join("b.zip"))).unwrap();
        let names: Vec<&str> = app.rows[1..].iter().map(|r| if let Row::Disk(i) = r { app.disk[*i].name.as_str() } else { "" }).collect();
        assert_eq!(names, ["sub", "a.txt", "b.zip"]);
        assert_eq!(app.chosen(), [app.rows[3]]);
        assert_eq!(app.chosen_archives(), [d.join("b.zip")]);
        assert_eq!(app.disk_chosen(), [d.join("b.zip")]);
        assert_eq!(app.up_target().map(|t| t.0), d.parent().map(|p| Crumb::Folder(p.to_path_buf())));
        let trail = app.trail("PC");
        assert_eq!(trail.last().map(|t| t.1.clone()), d.file_name().map(|n| n.to_string_lossy().into_owned()));
        assert!(app.show_folder(&d.join("missing"), None).is_err());
        assert_eq!(app.place, Place::Folder(d.clone()));
        app.show_drives(rt_scan::volumes::list(), None);
        assert_eq!(app.place, Place::Drives);
        assert!(app.rows.iter().all(|r| matches!(r, Row::Disk(_))));
    }

    #[test]
    fn the_add_form() {
        let d = crate::archive::tests::scratch("app-add");
        std::fs::write(d.join("a.txt"), "x").unwrap();
        std::fs::create_dir_all(d.join("photos")).unwrap();
        // A zip into a zip: never the file itself.
        std::fs::write(d.join("old.zip"), "z").unwrap();
        let mut z = AddForm::new(vec![d.join("old.zip")], d.clone(), Spec { kind: NewKind::Zip, ..Spec::default() });
        assert_eq!(z.name.text, "old (2).zip");
        z.name.text = "old.zip".into();
        assert!(!z.ready());
        let mut f = AddForm::new(vec![d.join("photos")], d.clone(), Spec::default());
        assert_eq!(f.name.text, "photos.7z");
        f.set_kind(NewKind::Tar(Some(Codec::Gzip)));
        assert_eq!(f.name.text, "photos.tar.gz");
        // A folder cannot be compressed alone.
        f.set_kind(NewKind::Single(Codec::Gzip));
        assert_eq!(f.spec.kind, NewKind::Tar(Some(Codec::Gzip)));
        f.type_text("x");
        assert_eq!((f.name.text.as_str(), f.ready()), ("x", true));
        f.type_text("y:z");
        f.field().move_caret(-1, false);
        f.field().delete(false);
        assert_eq!(f.name.text, "xz");
        f.field().delete(true);
        assert_eq!(f.name.text, "x");
        assert_eq!(f.targets(), vec![(vec![d.join("photos")], d.join("x"))]);
        // The password takes what a name does not, and only where there is one.
        f.in_password = true;
        f.type_text("a/b");
        assert_eq!(f.name.text, "xab");
        f.set_kind(NewKind::Zip);
        f.type_text("a/b");
        assert_eq!((f.spec().password.as_str(), f.spec.password.as_str()), ("a/b", ""));
        let mut g = AddForm::new(vec![d.join("a.txt"), d.join("photos")], d.clone(), Spec::default());
        g.each = true;
        std::fs::write(d.join("a.7z"), "taken").unwrap();
        let t = g.targets();
        assert_eq!(t[0].1, d.join("a (2).7z"));
        assert_eq!(t[1].1, d.join("photos.7z"));
        assert_eq!(free_path(&d.join("b.tar.gz")), d.join("b.tar.gz"));
    }

    #[test]
    fn keyboard_and_scroll() {
        let mut app = App::new();
        let many: Vec<(String, u64)> = (0..50).map(|i| (format!("f{i:02}.txt"), i)).collect();
        let refs: Vec<(&str, u64)> = many.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        app.set_opened(PathBuf::from("/a.zip"), listing(&refs));
        app.page = 10;
        app.move_cursor(25, false);
        assert_eq!(app.cursor, Some(25));
        assert_eq!(app.scroll, 16);
        app.move_cursor(2, true);
        assert_eq!(app.chosen().len(), 3);
        app.move_cursor(-100, false);
        assert_eq!((app.cursor, app.scroll), (Some(0), 0));
        app.scroll_by(1000);
        assert_eq!(app.scroll, 41);
    }
}
