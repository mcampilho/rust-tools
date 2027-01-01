//! End-to-end workflow tests: the application logic driven through a mock
//! host (no window), with real files in a temporary folder.

use super::*;
use crate::app::input::{Key, KeyInput};
use crate::io::encoding::Eol;
use std::cell::RefCell;
use std::collections::VecDeque;

#[derive(Default)]
struct MockHost {
    answers: RefCell<VecDeque<Answer>>,
    confirms: RefCell<VecDeque<bool>>,
    save_paths: RefCell<VecDeque<PathBuf>>,
    errors: RefCell<Vec<String>>,
    infos: RefCell<Vec<String>>,
    asked: RefCell<Vec<String>>,
    clipboard: RefCell<Option<String>>,
}

impl MockHost {
    fn answer(&self, a: Answer) -> &Self {
        self.answers.borrow_mut().push_back(a);
        self
    }
    fn confirm_next(&self, b: bool) -> &Self {
        self.confirms.borrow_mut().push_back(b);
        self
    }
    fn save_to(&self, p: &Path) -> &Self {
        self.save_paths.borrow_mut().push_back(p.to_path_buf());
        self
    }
}

impl Host for MockHost {
    fn ask_save(&self, name: &str) -> Answer {
        self.asked.borrow_mut().push(name.to_string());
        self.answers.borrow_mut().pop_front().expect("unexpected save prompt")
    }
    fn confirm(&self, title: &str, _text: &str) -> bool {
        self.asked.borrow_mut().push(title.to_string());
        self.confirms.borrow_mut().pop_front().expect("unexpected confirmation")
    }
    fn info(&self, _title: &str, text: &str) {
        self.infos.borrow_mut().push(text.to_string());
    }
    fn error(&self, _title: &str, text: &str) {
        self.errors.borrow_mut().push(text.to_string());
    }
    fn open_dialog(&self, _dir: Option<&Path>) -> Vec<PathBuf> {
        Vec::new()
    }
    fn save_dialog(&self, _name: &str, _dir: Option<&Path>) -> Option<PathBuf> {
        self.save_paths.borrow_mut().pop_front()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn choose_font(&self, _face: &str, _size: f32) -> Option<(String, f32)> {
        None
    }
    fn clipboard_get(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }
    fn clipboard_set(&self, text: &str) {
        *self.clipboard.borrow_mut() = Some(text.to_string());
    }
    fn reveal(&self, _path: &Path) {}
}

/// A fresh temporary folder for one test.
fn tmp(name: &str) -> PathBuf {
    // Numbered: two tests with the same name would empty each other's folder.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("rpad-test-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app_in(dir: &Path) -> App {
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let loc = Location::at(crate::storage::PLACE, data);
    App::new(loc, Settings::default())
}

fn text(app: &App) -> String {
    app.doc().buf.text.to_string()
}

/// Inserts text at the carets like typing (or a paste) would.
fn type_text(app: &mut App, s: &str, host: &dyn Host) {
    let _ = host;
    let s = s.to_string();
    app.edit(|b| b.insert_text(&s, false));
}

fn press(app: &mut App, key: Key, host: &dyn Host) {
    app.key(&KeyInput { key, ctrl: false, shift: false, alt: false, text: None }, host);
}

// ---------------------------------------------------------------- encodings and EOLs

#[test]
fn round_trips_preserve_bytes_for_each_encoding() {
    let dir = tmp("roundtrip");
    let h = MockHost::default();
    let mut utf16le = vec![0xFF, 0xFE];
    utf16le.extend("héllo\r\nwörld\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()));
    let mut utf16be = vec![0xFE, 0xFF];
    utf16be.extend("日本\nテキスト".encode_utf16().flat_map(|u| u.to_be_bytes()));
    let cases: Vec<(&str, Vec<u8>, Enc, Eol)> = vec![
        ("utf8.txt", "plain ascii\r\nsecond\r\n".as_bytes().to_vec(), Enc::Utf8, Eol::CrLf),
        ("utf8lf.txt", "ünïcödé\nline\n".as_bytes().to_vec(), Enc::Utf8, Eol::Lf),
        ("bom.txt", b"\xEF\xBB\xBFbom text\r\n".to_vec(), Enc::Utf8Bom, Eol::CrLf),
        ("le.txt", utf16le, Enc::Utf16Le, Eol::CrLf),
        ("be.txt", utf16be, Enc::Utf16Be, Eol::Lf),
        ("cr.txt", b"old\rmac\r".to_vec(), Enc::Utf8, Eol::Cr),
        ("1252.txt", b"caf\xE9 cr\xE8me\r\n".to_vec(), Enc::Legacy(encoding_rs::WINDOWS_1252), Eol::CrLf),
    ];
    for (name, bytes, enc, eol) in cases {
        let p = dir.join(name);
        std::fs::write(&p, &bytes).unwrap();
        let mut app = app_in(&dir);
        app.settings.local_history = false;
        assert!(app.open_path(&p, &h), "{name}");
        let d = app.doc();
        assert_eq!(d.enc, enc, "{name} encoding");
        assert_eq!(d.eol, eol, "{name} eol");
        assert!(!d.buf.text.to_string().contains('\r'), "{name}: text is stored with LF");
        // Edit and undo so the document is unchanged, then force a save.
        type_text(&mut app, "x", &h);
        app.dispatch(Command::Undo, &h);
        app.doc_mut().buf.mark_unsaved();
        assert!(app.save_doc(0, false, &h), "{name} save");
        assert_eq!(std::fs::read(&p).unwrap(), bytes, "{name}: bytes preserved");
    }
    assert!(h.errors.borrow().is_empty(), "{:?}", h.errors.borrow());
}

#[test]
fn eol_conversion_on_save() {
    let dir = tmp("eol");
    let h = MockHost::default();
    let p = dir.join("a.txt");
    std::fs::write(&p, "a\r\nb\r\nc").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    app.dispatch(Command::SetEol(1), &h);
    assert!(app.doc().is_modified(), "changing the EOL marks the document modified");
    assert!(app.save_doc(0, false, &h));
    assert_eq!(std::fs::read(&p).unwrap(), b"a\nb\nc");
    app.dispatch(Command::SetEol(0), &h);
    app.save_doc(0, false, &h);
    assert_eq!(std::fs::read(&p).unwrap(), b"a\r\nb\r\nc");
}

#[test]
fn mixed_eol_is_reported_and_normalized_to_majority() {
    let dir = tmp("mixed");
    let h = MockHost::default();
    let p = dir.join("m.txt");
    std::fs::write(&p, "a\r\nb\r\nc\nd").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    assert_eq!(app.doc().eol, Eol::CrLf);
    assert!(matches!(app.doc().notice, Some(Notice::MixedEol(_))), "mixed line endings are reported");
}

#[test]
fn unmappable_characters_refuse_to_save_and_keep_the_file() {
    let dir = tmp("unmappable");
    let h = MockHost::default();
    let p = dir.join("l.txt");
    std::fs::write(&p, b"caf\xE9\r\n").unwrap();
    let mut app = app_in(&dir);
    app.settings.local_history = false;
    app.open_path(&p, &h);
    app.doc_mut().buf.set_caret(0);
    type_text(&mut app, "日本", &h);
    assert!(!app.save_doc(0, false, &h));
    assert_eq!(h.errors.borrow().len(), 1);
    assert!(h.errors.borrow()[0].contains("line 1"), "{}", h.errors.borrow()[0]);
    assert_eq!(std::fs::read(&p).unwrap(), b"caf\xE9\r\n", "file untouched");
    assert!(app.doc().is_modified());
    // Switching to UTF-8 makes it savable.
    app.dispatch(Command::SetEncoding(0), &h);
    assert!(app.save_doc(0, false, &h));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "日本café\r\n");
}

#[test]
fn changing_to_an_encoding_that_cannot_hold_the_text_is_refused() {
    let dir = tmp("setenc");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "€ and 日本", &h);
    let before = app.doc().enc;
    app.dispatch(Command::SetEncoding(4), &h); // Windows-1252
    assert_eq!(app.doc().enc, before);
    assert_eq!(h.errors.borrow().len(), 1);
}

#[test]
fn reopen_with_encoding() {
    let dir = tmp("reopen");
    let h = MockHost::default();
    let p = dir.join("k.txt");
    // "Привет" in KOI8-R; not valid UTF-8, so a legacy code page is guessed first.
    let (bytes, _, _) = encoding_rs::KOI8_R.encode("Привет");
    std::fs::write(&p, &bytes).unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    let koi = Enc::all().iter().position(|e| *e == Enc::Legacy(encoding_rs::KOI8_R)).unwrap();
    app.dispatch(Command::ReopenWithEncoding(koi as u8), &h);
    assert_eq!(text(&app), "Привет");
    assert!(!app.doc().is_modified());
}

#[test]
fn binary_files_open_read_only() {
    let dir = tmp("binary");
    let h = MockHost::default();
    let p = dir.join("b.bin");
    std::fs::write(&p, b"MZ\x00\x01\x02binary\x00data").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    assert!(app.doc().view_only);
    type_text(&mut app, "x", &h);
    assert!(!app.doc().is_modified(), "edits are blocked");
    assert!(!app.save_doc(0, false, &h));
    assert_eq!(std::fs::read(&p).unwrap(), b"MZ\x00\x01\x02binary\x00data");
}

#[test]
fn missing_file_reports_an_error() {
    let dir = tmp("missing");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    assert!(!app.open_path(&dir.join("nope.txt"), &h));
    assert_eq!(h.errors.borrow().len(), 1);
    // A command-line argument for a new file opens an empty tab instead.
    assert!(app.open_arg(&dir.join("new.txt"), &h));
    assert!(app.doc().path.is_some() && app.doc().buf.is_empty());
    assert!(!dir.join("new.txt").exists(), "nothing is written before saving");
    type_text(&mut app, "hi", &h);
    assert!(app.save_doc(app.active, false, &h));
    assert_eq!(std::fs::read_to_string(dir.join("new.txt")).unwrap(), "hi");
}

// ---------------------------------------------------------------- tabs and indentation

#[test]
fn tab_key_inserts_spaces_or_tabs() {
    let dir = tmp("tabs");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.settings.use_tabs = false;
    app.settings.tab_width = 4;
    press(&mut app, Key::Tab, &h);
    assert_eq!(text(&app), "    ");
    press(&mut app, Key::Backspace, &h);
    assert_eq!(text(&app), "", "backspace removes a whole soft tab");
    app.settings.use_tabs = true;
    press(&mut app, Key::Tab, &h);
    type_text(&mut app, "x", &h);
    assert_eq!(text(&app), "\tx");
    // Auto-indent keeps the indentation on Enter.
    press(&mut app, Key::Enter, &h);
    type_text(&mut app, "y", &h);
    assert_eq!(text(&app), "\tx\n\ty");
}

#[test]
fn indent_conversion_commands() {
    let dir = tmp("indentconv");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.settings.tab_width = 4;
    type_text(&mut app, "\ta\n\t\tb", &h);
    app.dispatch(Command::IndentToSpaces, &h);
    assert_eq!(text(&app), "    a\n        b");
    app.dispatch(Command::IndentToTabs, &h);
    assert_eq!(text(&app), "\ta\n\t\tb");
}

// ---------------------------------------------------------------- prompts

#[test]
fn closing_a_modified_tab_prompts() {
    let dir = tmp("prompt");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "draft", &h);
    // Cancel keeps the tab.
    h.answer(Answer::Cancel);
    assert!(!app.close_doc(0, &h));
    assert_eq!(text(&app), "draft");
    // Yes with a cancelled Save As keeps it too.
    h.answer(Answer::Yes);
    assert!(!app.close_doc(0, &h));
    assert_eq!(app.docs.len(), 1);
    assert_eq!(text(&app), "draft");
    // Yes and a path saves and closes.
    let p = dir.join("draft.txt");
    h.answer(Answer::Yes).save_to(&p);
    assert!(app.close_doc(0, &h));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "draft");
    // No discards.
    type_text(&mut app, "throwaway", &h);
    h.answer(Answer::No);
    assert!(app.close_doc(0, &h));
    assert!(text(&app).is_empty());
    assert_eq!(h.asked.borrow().len(), 4);
}

#[test]
fn unmodified_tabs_close_without_prompt() {
    let dir = tmp("noprompt");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.dispatch(Command::New, &h);
    assert_eq!(app.docs.len(), 2);
    app.dispatch(Command::CloseTab, &h);
    assert_eq!(app.docs.len(), 1);
    assert!(h.asked.borrow().is_empty());
}

#[test]
fn last_tab_close_behaviour() {
    let dir = tmp("lasttab");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.settings.last_tab_close = LastTabClose::KeepEmpty;
    app.dispatch(Command::CloseTab, &h);
    assert_eq!(app.docs.len(), 1);
    assert!(!app.close_window);
    app.settings.last_tab_close = LastTabClose::CloseWindow;
    app.dispatch(Command::CloseTab, &h);
    assert!(app.close_window, "closing the last tab closes the window");
}

#[test]
fn confirm_all_stops_on_cancel() {
    let dir = tmp("confirmall");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "one", &h);
    app.dispatch(Command::New, &h);
    type_text(&mut app, "two", &h);
    h.answer(Answer::No).answer(Answer::Cancel);
    assert!(!app.confirm_all(&h));
    assert_eq!(h.asked.borrow().len(), 2);
}

#[test]
fn reopen_closed_tab() {
    let dir = tmp("reopenclosed");
    let h = MockHost::default();
    let p = dir.join("r.txt");
    std::fs::write(&p, "hello").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    app.dispatch(Command::CloseTab, &h);
    assert!(app.doc().path.is_none());
    app.dispatch(Command::ReopenClosed, &h);
    assert_eq!(app.doc().path.as_deref(), Some(p.as_path()));
    assert_eq!(text(&app), "hello");
}

#[test]
fn save_over_externally_changed_file_asks() {
    let dir = tmp("external");
    let h = MockHost::default();
    let p = dir.join("e.txt");
    std::fs::write(&p, "original").unwrap();
    let mut app = app_in(&dir);
    app.settings.local_history = false;
    app.open_path(&p, &h);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, "changed elsewhere, and longer").unwrap();
    app.check_external_changes();
    assert_eq!(app.doc().notice, Some(Notice::ChangedOnDisk));
    // Reload brings the new text (no local changes, so no prompt).
    app.reload(0, None, &h);
    assert_eq!(text(&app), "changed elsewhere, and longer");
    assert!(app.doc().notice.is_none());
    // Change again, then try to save local edits: declining keeps the disk file.
    app.doc_mut().buf.set_caret(0);
    type_text(&mut app, "mine ", &h);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, "third version").unwrap();
    h.confirm_next(false);
    assert!(!app.save_doc(0, false, &h));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "third version");
    h.confirm_next(true);
    assert!(app.save_doc(0, false, &h));
    assert!(std::fs::read_to_string(&p).unwrap().starts_with("mine "));
}

// ---------------------------------------------------------------- background saving

/// An app whose window would be woken by the saver (here: nothing to wake).
fn app_with_waker(dir: &Path) -> App {
    let mut app = app_in(dir);
    app.waker = Some(Arc::new(|| {}));
    app
}

/// Saves the background worker has not finished.
fn pending_saves(app: &App) -> usize {
    app.saver.as_ref().map_or(0, |s| s.pending())
}

#[test]
fn background_save_writes_the_file_and_cleans_the_document() {
    let dir = tmp("bgsave");
    let h = MockHost::default();
    let p = dir.join("b.txt");
    std::fs::write(&p, "old").unwrap();
    let mut app = app_with_waker(&dir);
    app.open_path(&p, &h);
    type_text(&mut app, "new ", &h);
    assert!(app.doc().is_modified());
    app.dispatch(Command::Save, &h);
    assert_eq!(pending_saves(&app), 1);
    assert!(app.doc().is_modified(), "still modified until the worker is done");
    app.wait_saves(&h);
    assert_eq!(pending_saves(&app), 0);
    assert!(!app.doc().is_modified());
    assert_eq!(app.doc().saving, 0);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "new old");
    assert!(app.doc().changed_on_disk() == Some(false), "the new stamp is ours");
    assert!(h.errors.borrow().is_empty());
}

#[test]
fn text_typed_while_saving_stays_modified() {
    let dir = tmp("bgedit");
    let h = MockHost::default();
    let p = dir.join("b.txt");
    std::fs::write(&p, "x").unwrap();
    let mut app = app_with_waker(&dir);
    app.open_path(&p, &h);
    type_text(&mut app, "first ", &h);
    app.dispatch(Command::Save, &h);
    type_text(&mut app, "second ", &h);
    app.wait_saves(&h);
    // The file has the text as it was when Save was asked for; the document keeps the rest.
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "first x");
    assert!(app.doc().is_modified());
    assert_eq!(text(&app), "first second x");
    // Saving again (now on the spot) writes everything.
    assert!(app.save_doc(0, false, &h));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "first second x");
    assert!(!app.doc().is_modified());
}

#[test]
fn closing_a_tab_waits_for_its_save() {
    let dir = tmp("bgclose");
    let h = MockHost::default();
    let p = dir.join("b.txt");
    std::fs::write(&p, "x").unwrap();
    let mut app = app_with_waker(&dir);
    app.open_path(&p, &h);
    type_text(&mut app, "kept ", &h);
    app.dispatch(Command::Save, &h);
    // No prompt: the save finishes first, so there is nothing left to ask about.
    assert!(app.close_doc(0, &h));
    assert!(h.asked.borrow().is_empty());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "kept x");
}

#[test]
fn background_save_failure_is_reported_and_keeps_the_document_modified() {
    let dir = tmp("bgfail");
    let h = MockHost::default();
    let p = dir.join("b.txt");
    std::fs::write(&p, "x").unwrap();
    let mut app = app_with_waker(&dir);
    app.settings.local_history = false;
    app.open_path(&p, &h);
    // Not representable in the file's encoding: refused by the worker, nothing written.
    app.doc_mut().enc = Enc::Legacy(encoding_rs::WINDOWS_1252);
    type_text(&mut app, "😀", &h);
    app.dispatch(Command::Save, &h);
    app.wait_saves(&h);
    assert_eq!(h.errors.borrow().len(), 1);
    assert!(app.doc().is_modified());
    assert_eq!(app.doc().saving, 0);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "x");
}

#[test]
fn no_waker_means_saving_on_the_spot() {
    let dir = tmp("nowaker");
    let h = MockHost::default();
    let p = dir.join("b.txt");
    std::fs::write(&p, "x").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    type_text(&mut app, "now ", &h);
    app.dispatch(Command::Save, &h);
    assert_eq!(pending_saves(&app), 0);
    assert!(!app.doc().is_modified());
}

#[test]
fn deleted_file_is_detected() {
    let dir = tmp("deleted");
    let h = MockHost::default();
    let p = dir.join("d.txt");
    std::fs::write(&p, "x").unwrap();
    let mut app = app_in(&dir);
    app.open_path(&p, &h);
    std::fs::remove_file(&p).unwrap();
    app.check_external_changes();
    assert_eq!(app.doc().notice, Some(Notice::Deleted));
}

// ---------------------------------------------------------------- search and replace

#[test]
fn find_and_replace_all_with_preview_and_undo() {
    let dir = tmp("replace");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "cat Cat cat\ncatalog", &h);
    app.find.visible = true;
    app.find.find.set("cat");
    app.find.word = true;
    app.find.invalidate();
    app.update_matches();
    assert_eq!(app.find.total, 3, "case-insensitive whole words");
    app.find.case = true;
    app.find.invalidate();
    app.update_matches();
    assert_eq!(app.find.total, 2);
    app.find.replace.set("dog");
    // Declining the preview changes nothing.
    h.confirm_next(false);
    app.replace_all(&h);
    assert_eq!(text(&app), "cat Cat cat\ncatalog");
    h.confirm_next(true);
    app.replace_all(&h);
    assert_eq!(text(&app), "dog Cat dog\ncatalog");
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), "cat Cat cat\ncatalog", "one undo step");
}

#[test]
fn regex_replace_with_groups() {
    let dir = tmp("regex");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "2024-01-31\n1999-12-01", &h);
    app.find.find.set(r"(\d+)-(\d+)-(\d+)");
    app.find.regex = true;
    app.find.replace.set("$3/$2/$1");
    h.confirm_next(true);
    app.replace_all(&h);
    assert_eq!(text(&app), "31/01/2024\n01/12/1999");
}

#[test]
fn invalid_regex_is_reported_not_applied() {
    let dir = tmp("badregex");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "abc", &h);
    app.find.visible = true;
    app.find.find.set("(unclosed");
    app.find.regex = true;
    app.find.invalidate();
    app.update_matches();
    assert!(app.find.error.is_some());
    app.find.replace.set("x");
    app.replace_all(&h);
    assert_eq!(text(&app), "abc");
    assert_eq!(h.errors.borrow().len(), 1);
}

#[test]
fn find_next_wraps_around() {
    let dir = tmp("findnext");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "one two one", &h);
    app.find.find.set("one");
    app.find.invalidate();
    app.find_step(true, &h);
    let s = app.doc().buf.primary_sel();
    assert_eq!((s.start(), s.end()), (0, 3), "wraps to the first match");
    app.find_step(true, &h);
    let s = app.doc().buf.primary_sel();
    assert_eq!((s.start(), s.end()), (8, 11));
}

// ---------------------------------------------------------------- recovery and session

#[test]
fn crash_recovery_round_trip() {
    let dir = tmp("recovery");
    let h = MockHost::default();
    let p = dir.join("file.txt");
    std::fs::write(&p, "on disk").unwrap();
    {
        let mut app = app_in(&dir);
        app.settings.recovery = true;
        type_text(&mut app, "unsaved note", &h);
        app.open_path(&p, &h);
        app.doc_mut().buf.set_caret(0);
        type_text(&mut app, "edited ", &h);
        app.write_recovery(true);
        // Simulates a crash: no save, no prompt.
    }
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "on disk", "recovery never touches the original");
    let mut app = app_in(&dir);
    app.settings.recovery = true;
    assert!(app.restore_session(&h));
    assert_eq!(app.docs.len(), 2);
    let untitled = app.docs.iter().find(|d| d.path.is_none()).unwrap();
    assert_eq!(untitled.buf.text.to_string(), "unsaved note");
    assert!(untitled.is_modified());
    let file = app.docs.iter().find(|d| d.path.is_some()).unwrap();
    assert_eq!(file.buf.text.to_string(), "edited on disk");
    assert!(file.is_modified());
}

#[test]
fn recovery_can_be_disabled() {
    let dir = tmp("norecovery");
    let h = MockHost::default();
    {
        let mut app = app_in(&dir);
        app.settings.recovery = false;
        app.settings.restore_session = false;
        type_text(&mut app, "secret", &h);
        app.write_recovery(true);
    }
    let rdir = dir.join("data").join(session::RECOVERY_DIR);
    let files = std::fs::read_dir(&rdir).map(|r| r.count()).unwrap_or(0);
    assert_eq!(files, 0, "no recovery files are written");
    let mut app = app_in(&dir);
    app.settings.recovery = false;
    app.settings.restore_session = false;
    assert!(!app.restore_session(&h));
}

#[test]
fn saving_removes_recovery_file() {
    let dir = tmp("recoveryclean");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.settings.recovery = true;
    type_text(&mut app, "draft", &h);
    app.write_recovery(true);
    let rdir = dir.join("data").join(session::RECOVERY_DIR);
    assert_eq!(std::fs::read_dir(&rdir).unwrap().count(), 1);
    h.save_to(&dir.join("x.txt"));
    assert!(app.save_doc(0, false, &h));
    assert_eq!(std::fs::read_dir(&rdir).unwrap().count(), 0);
}

#[test]
fn session_restores_saved_files_and_caret() {
    let dir = tmp("session");
    let h = MockHost::default();
    let p = dir.join("s.txt");
    std::fs::write(&p, "line1\nline2\nline3").unwrap();
    {
        let mut app = app_in(&dir);
        app.settings.restore_session = true;
        app.open_path(&p, &h);
        app.goto_line(2, None);
        app.write_recovery(true);
    }
    let mut app = app_in(&dir);
    app.settings.restore_session = true;
    assert!(app.restore_session(&h));
    assert_eq!(app.doc().path.as_deref(), Some(p.as_path()));
    assert_eq!(app.doc().buf.line_of(app.doc().buf.primary_sel().head), 2);
}

#[test]
fn local_history_snapshot_before_save() {
    let dir = tmp("history");
    let h = MockHost::default();
    let p = dir.join("h.txt");
    std::fs::write(&p, "version 1").unwrap();
    let mut app = app_in(&dir);
    app.settings.local_history = true;
    app.open_path(&p, &h);
    app.dispatch(Command::SelectAll, &h);
    type_text(&mut app, "version 2", &h);
    assert!(app.save_doc(0, false, &h));
    let snaps = session::list_snapshots(&app.location, &p);
    assert_eq!(snaps.len(), 1);
    assert_eq!(std::fs::read_to_string(&snaps[0].0).unwrap(), "version 1");
}

// ---------------------------------------------------------------- text tools and editing

#[test]
fn text_tools_are_undoable() {
    let dir = tmp("tools");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "pear\napple\npear\n  banana  ", &h);
    let original = text(&app);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::SortAsc, &h);
    assert_eq!(text(&app), "  banana  \napple\npear\npear");
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), original);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::Dedupe, &h);
    assert_eq!(text(&app), "pear\napple\n  banana  ");
    app.dispatch(Command::Undo, &h);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::Upper, &h);
    assert_eq!(text(&app), "PEAR\nAPPLE\nPEAR\n  BANANA  ");
    app.dispatch(Command::Undo, &h);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::TrimTrailing, &h);
    assert_eq!(text(&app), "pear\napple\npear\n  banana");
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), original);
}

#[test]
fn escaping_tools() {
    let dir = tmp("escape");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "<a href=\"x\">&</a>", &h);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::XmlEscape, &h);
    assert_eq!(text(&app), "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;");
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::XmlUnescape, &h);
    assert_eq!(text(&app), "<a href=\"x\">&</a>");
}

#[test]
fn line_operations() {
    let dir = tmp("lines");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "a\nb\nc", &h);
    app.goto_line(1, None);
    app.dispatch(Command::Duplicate, &h);
    assert_eq!(text(&app), "a\nb\nb\nc");
    app.dispatch(Command::DeleteLine, &h);
    assert_eq!(text(&app), "a\nb\nc");
    app.goto_line(0, None);
    app.dispatch(Command::MoveLineDown, &h);
    assert_eq!(text(&app), "b\na\nc");
    app.dispatch(Command::MoveLineUp, &h);
    assert_eq!(text(&app), "a\nb\nc");
    app.dispatch(Command::JoinLines, &h);
    assert_eq!(text(&app), "a b\nc");
}

#[test]
fn multi_caret_typing() {
    let dir = tmp("multicaret");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "x = 1\nx = 2\ny = 3", &h);
    app.doc_mut().buf.set_sels(vec![Sel::new(0, 1)], 0);
    app.dispatch(Command::AddNextOccurrence, &h);
    assert_eq!(app.doc().buf.sels.len(), 2);
    type_text(&mut app, "value", &h);
    assert_eq!(text(&app), "value = 1\nvalue = 2\ny = 3");
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), "x = 1\nx = 2\ny = 3");
}

#[test]
fn copy_cut_paste_through_host_clipboard() {
    let dir = tmp("clip");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "hello world", &h);
    app.doc_mut().buf.set_sels(vec![Sel::new(0, 5)], 0);
    app.dispatch(Command::Cut, &h);
    assert_eq!(h.clipboard.borrow().as_deref(), Some("hello"));
    assert_eq!(text(&app), " world");
    app.doc_mut().buf.set_caret(6);
    // Windows clipboard text uses CRLF; it is normalized on paste.
    *h.clipboard.borrow_mut() = Some("!\r\nnext".into());
    app.dispatch(Command::Paste, &h);
    assert_eq!(text(&app), " world!\nnext");
}

#[test]
fn xml_check_and_format() {
    let dir = tmp("xml");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "<a><b>text</b>\n<c/></x>", &h);
    app.dispatch(Command::XmlCheck, &h);
    let msg = h.errors.borrow().last().cloned().or_else(|| h.infos.borrow().last().cloned()).unwrap_or_default();
    assert!(msg.contains("line 2") || msg.contains("Line 2"), "error location reported: {msg}");
    let before = text(&app);
    app.dispatch(Command::XmlFormat, &h);
    assert_eq!(text(&app), before, "invalid XML is not reformatted");
    app.dispatch(Command::SelectAll, &h);
    type_text(&mut app, "<a><b>x</b><c/></a>", &h);
    app.settings.use_tabs = false;
    app.settings.tab_width = 2;
    h.confirm_next(true);
    app.dispatch(Command::XmlFormat, &h);
    assert_eq!(text(&app), "<a>\n  <b>x</b>\n  <c/>\n</a>");
}

// ---------------------------------------------------------------- large files

#[test]
fn large_file_opens_with_heavy_features_off() {
    let dir = tmp("large");
    let h = MockHost::default();
    let p = dir.join("big.log");
    let line = "2024-01-01 12:00:00 INFO request handled in 12ms id=abcdef0123456789\n";
    let n = (file::LARGE_FILE_SIZE as usize / line.len()) + 1000;
    std::fs::write(&p, line.repeat(n)).unwrap();
    let t = Instant::now();
    let mut app = app_in(&dir);
    assert!(app.open_path(&p, &h));
    let open_time = t.elapsed();
    assert!(app.doc().large);
    assert!(!app.doc().hl.enabled, "highlighting is off for large files");
    assert_eq!(app.doc().buf.line_count(), n + 1);
    // Editing at the end and undo work on the rope.
    app.doc_mut().buf.move_doc(true, false);
    type_text(&mut app, "tail", &h);
    assert!(app.doc().is_modified());
    app.dispatch(Command::Undo, &h);
    assert!(!app.doc().is_modified());
    eprintln!("opened {} MB in {open_time:?}", line.len() * n / (1 << 20));
}

// ---------------------------------------------------------------- palette

#[test]
fn palette_typing_filters_and_runs_commands() {
    let dir = tmp("palette");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "b\na", &h);
    app.dispatch(Command::SelectAll, &h);
    app.dispatch(Command::CommandPalette, &h);
    assert_eq!(app.focus, Focus::Palette);
    // Printable keys are not consumed by the key handler; they arrive as text.
    let k = KeyInput { key: Key::Char('s'), ctrl: false, shift: false, alt: false, text: Some("s".into()) };
    assert!(!app.key(&k, &h));
    app.text_input("ort asc", &h);
    let p = app.palette.as_ref().unwrap();
    assert!(!p.shown.is_empty());
    assert!(p.items[p.shown[0]].label.contains("Ascending"), "{}", p.items[p.shown[0]].label);
    press(&mut app, Key::Enter, &h);
    assert_eq!(text(&app), "a\nb");
    assert!(app.palette.is_none());
}

#[test]
fn goto_line_palette_moves_while_typing() {
    let dir = tmp("gotoline");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "1\n2\n3\n4", &h);
    app.dispatch(Command::GotoLine, &h);
    app.text_input("3", &h);
    assert_eq!(app.doc().buf.line_of(app.doc().buf.primary_sel().head), 2);
}

/// The keyboard shortcuts in the message panel, to look at:
/// `cargo test -p rpad shortcuts_panel -- --ignored` → `target/screens/shortcuts-*.png`.
#[test]
#[ignore]
fn shortcuts_panel() {
    let Ok(mut g) = rt_gfx::gfx::Gfx::new() else { return };
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h, dark) in [("shortcuts-wide", 1300u32, 760u32, false), ("shortcuts-small", 900, 600, true)] {
        g.resize(w, h);
        g.clear(rt_gfx::gfx::Color::rgb(if dark { 0x1E1E1E } else { 0xFFFFFF }));
        let st = rt_gfx::dialog::DialogStyle {
            dark,
            text: rt_gfx::gfx::Color::rgb(if dark { 0xE4E4E4 } else { 0x1B1B1B }),
            dim: rt_gfx::gfx::Color::rgb(0x8A8A8A),
            border: rt_gfx::gfx::Color::rgb(0x7A7A7A),
        };
        let full = rt_gfx::gfx::Rect::new(0.0, 0.0, w as f32, h as f32);
        rt_gfx::dialog::draw_message(&mut g, full, &st, 1.0, &tr("Keyboard shortcuts"), &shortcuts_text());
        g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}

// ---------------------------------------------------------------- indentation, bookmarks, pairs, following

/// Types as the keyboard does, a character at a time.
fn keys(app: &mut App, s: &str, host: &dyn Host) {
    for c in s.chars() {
        app.text_input(&c.to_string(), host);
    }
}

fn open(app: &mut App, dir: &Path, name: &str, body: &str, h: &MockHost) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    assert!(app.open_path(&p, h));
    p
}

#[test]
fn each_document_keeps_its_own_indentation() {
    let dir = tmp("indent-doc");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.settings.use_tabs = false;
    app.settings.tab_width = 4;
    open(&mut app, &dir, "a.json", "{\n  \"a\": {\n    \"b\": 1\n  }\n}\n", &h);
    assert_eq!((app.indent_cfg().use_tabs, app.tab_width()), (false, 2));
    open(&mut app, &dir, "Makefile", "all:\n", &h);
    assert_eq!((app.indent_cfg().use_tabs, app.tab_width()), (true, 4));
    let end = app.doc().buf.len();
    app.doc_mut().buf.set_caret(end);
    press(&mut app, Key::Tab, &h);
    assert_eq!(text(&app), "all:\n\t");
    // A choice is for this document only; the default stays.
    app.dispatch(Command::TabWidth(8), &h);
    assert_eq!((app.tab_width(), app.settings.tab_width), (8, 4));
    app.dispatch(Command::New, &h);
    assert_eq!(app.tab_width(), 4);
    app.dispatch(Command::TabWidth(3), &h);
    assert_eq!(app.settings.tab_width, 3);
    // Without detection every document follows the settings, except where the user chose.
    app.dispatch(Command::DetectIndent, &h);
    app.activate(app.docs.iter().position(|d| d.display_name() == "a.json").unwrap());
    assert_eq!(app.tab_width(), 3);
}

#[test]
fn brackets_and_quotes_close_themselves() {
    let dir = tmp("pairs");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.rs", "", &h);
    keys(&mut app, "f(", &h);
    assert_eq!(text(&app), "f()");
    keys(&mut app, "\"x\"", &h);
    assert_eq!(text(&app), "f(\"x\")");
    keys(&mut app, ");", &h);
    assert_eq!(text(&app), "f(\"x\");");
    // Backspace takes both; not once something else was typed there by hand.
    keys(&mut app, "[", &h);
    press(&mut app, Key::Backspace, &h);
    assert_eq!(text(&app), "f(\"x\");");
    // Before a word nothing is added.
    app.doc_mut().buf.set_caret(0);
    keys(&mut app, "(", &h);
    assert_eq!(text(&app), "(f(\"x\");");
    // A selection is wrapped and stays selected.
    app.doc_mut().buf.set_sels(vec![Sel::new(1, 2)], 0);
    keys(&mut app, "[", &h);
    assert_eq!(text(&app), "([f](\"x\");");
    assert_eq!(app.doc().buf.selected_texts(), ["f"]);
    // Off: as typed.
    app.dispatch(Command::AutoClose, &h);
    app.dispatch(Command::SelectAll, &h);
    keys(&mut app, "(", &h);
    assert_eq!(text(&app), "(");
}

#[test]
fn apostrophes_in_prose_and_comments_stay_single() {
    let dir = tmp("apostrophes");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    keys(&mut app, "it's 'so' \"x", &h);
    assert_eq!(text(&app), "it's 'so' \"x");
    open(&mut app, &dir, "a.py", "", &h);
    keys(&mut app, "# don't 'x", &h);
    press(&mut app, Key::Enter, &h);
    keys(&mut app, "s = '", &h);
    assert!(text(&app).ends_with("# don't 'x\ns = ''"), "{}", text(&app));
}

#[test]
fn several_carets_close_together() {
    let dir = tmp("pairs-multi");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "a\nb", &h);
    app.doc_mut().buf.set_sels(vec![Sel::caret(1), Sel::caret(3)], 0);
    keys(&mut app, "(", &h);
    assert_eq!(text(&app), "a()\nb()");
    keys(&mut app, "1)", &h);
    assert_eq!(text(&app), "a(1)\nb(1)");
    keys(&mut app, "!", &h);
    assert_eq!(text(&app), "a(1)!\nb(1)!");
}

#[test]
fn bookmark_commands() {
    let dir = tmp("bookmarks");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.txt", "a1\nb\na2\nc", &h);
    let line = |app: &App| app.doc().buf.line_of(app.doc().buf.primary_sel().head);
    app.find.find.text = "a\\d".into();
    app.find.regex = true;
    app.dispatch(Command::BookmarkMatches, &h);
    assert_eq!(app.doc().buf.marks.iter().copied().collect::<Vec<_>>(), [0, 2]);
    app.dispatch(Command::NextBookmark, &h);
    assert_eq!(line(&app), 2);
    app.dispatch(Command::NextBookmark, &h);
    assert_eq!(line(&app), 0, "goes round");
    app.dispatch(Command::PrevBookmark, &h);
    assert_eq!(line(&app), 2);
    app.dispatch(Command::CutBookmarked, &h);
    assert_eq!(text(&app), "b\nc");
    assert_eq!(h.clipboard_get().as_deref(), Some("a1\na2\n"));
    app.dispatch(Command::Undo, &h);
    assert_eq!((text(&app).as_str(), app.doc().buf.marks.len()), ("a1\nb\na2\nc", 2));
    app.dispatch(Command::DeleteUnbookmarked, &h);
    assert_eq!(text(&app), "a1\na2");
    app.dispatch(Command::ClearBookmarks, &h);
    assert!(app.doc().buf.marks.is_empty());
}

#[test]
fn occurrences_of_the_word_at_the_caret() {
    let dir = tmp("occurrences");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.txt", "foo food foo\nFoo foo", &h);
    app.last_edit = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5)).unwrap();
    app.doc_mut().buf.set_caret(1);
    let cols = |app: &App, l: usize| {
        let b = &app.doc().buf;
        let chars: Vec<char> = b.line_text(l).chars().collect();
        app.word_to_mark().unwrap().in_line(&chars, b.line_start(l))
    };
    assert_eq!((cols(&app, 0), cols(&app, 1)), (vec![(9, 12)], vec![(4, 7)]));
    // Part of a word: wherever it is.
    app.doc_mut().buf.set_sels(vec![Sel::new(0, 2)], 0);
    assert_eq!(cols(&app, 0), [(4, 6), (9, 11)]);
    app.dispatch(Command::MarkOccurrences, &h);
    assert!(app.word_to_mark().is_none());
}

#[test]
fn arguments_with_a_position() {
    for (s, want) in [
        ("a.rs:12", Some(("a.rs", 12, None))),
        ("C:\\x\\a.rs:12:5", Some(("C:\\x\\a.rs", 12, Some(5)))),
        ("a.rs:12:5:", Some(("a.rs", 12, Some(5)))),
        ("a.cs(7,3)", Some(("a.cs", 7, Some(3)))),
        ("a.cs(7)", Some(("a.cs", 7, None))),
        ("C:\\x\\a.rs", None),
        ("a (copy).txt", None),
    ] {
        assert_eq!(super::split_position(s), want, "{s}");
    }
    let dir = tmp("position");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let p = dir.join("a.txt");
    std::fs::write(&p, "one\ntwo\nthree").unwrap();
    assert!(app.open_arg(Path::new(&format!("{}:2:3", p.display())), &h));
    assert_eq!(app.doc().path.as_deref(), Some(p.as_path()));
    assert_eq!(app.doc().buf.primary_sel().head, 6);
}

#[test]
fn files_changed_outside_reload_by_themselves() {
    let dir = tmp("auto-reload");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let p = open(&mut app, &dir, "a.txt", "one\ntwo\n", &h);
    app.doc_mut().buf.marks.insert(1);
    std::fs::write(&p, "one\ntwo\nthree\n").unwrap();
    assert!(!app.auto_reload(), "off by default");
    app.dispatch(Command::OptAutoReload, &h);
    assert!(app.auto_reload());
    assert_eq!(text(&app), "one\ntwo\nthree\n");
    assert!(app.doc().buf.marks.contains(&1) && !app.doc().is_modified());
    // Unsaved changes are never replaced.
    keys(&mut app, "x", &h);
    std::fs::write(&p, "other text here\n").unwrap();
    assert!(!app.auto_reload());
    assert!(text(&app).contains('x'));
}

#[test]
fn following_a_log() {
    let dir = tmp("follow");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let p = open(&mut app, &dir, "a.log", "one\n", &h);
    app.dispatch(Command::FollowFile, &h);
    assert!(app.checked(Command::FollowFile) && !app.doc().editable());
    let wait = |app: &mut App, want: &str| {
        for _ in 0..100 {
            app.poll_follow();
            if text(app) == want {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("{:?} is not {want:?}", text(app));
    };
    {
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"two\n").unwrap();
    }
    wait(&mut app, "one\ntwo\n");
    assert_eq!(app.doc().buf.primary_sel().head, app.doc().buf.len(), "stays at the end");
    assert!(!app.doc().is_modified());
    keys(&mut app, "x", &h);
    assert_eq!(text(&app), "one\ntwo\n");
    // Started again from nothing, as a rotated log.
    std::fs::write(&p, "new\n").unwrap();
    wait(&mut app, "new\n");
    app.dispatch(Command::FollowFile, &h);
    keys(&mut app, "x", &h);
    assert_eq!(text(&app), "new\nx");
}

/// Bookmarks, occurrences and a followed file, to look at:
/// `cargo test -p rpad marks_picture -- --ignored` → `target/screens/marks-*.png`.
#[test]
#[ignore]
fn marks_picture() {
    use crate::ui::gfx::{Color, Gfx};
    let Ok(mut g) = Gfx::new() else { return };
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tmp("picture");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let code =
        "fn total(items: &[Item]) -> u32 {\n  let mut total = 0;\n  for item in items {\n    total += item.price;\n  }\n  total\n}\n";
    open(&mut app, &dir, "cart.rs", &code.repeat(12), &h);
    app.doc_mut().buf.marks.extend([1, 3, 10, 60]);
    app.doc_mut().buf.set_caret(code.find("total =").unwrap() + 1);
    app.last_edit = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5)).unwrap();
    for (name, dark) in [("marks-dark", true), ("marks-light", false), ("marks-follow", true)] {
        if name == "marks-follow" {
            open(&mut app, &dir, "server.log", "10:00 INFO started\n10:01 WARN slow\n10:02 ERROR lost\n", &h);
            app.dispatch(Command::FollowFile, &h);
        }
        g.resize(1000, 560);
        let inp = crate::ui::Input { caret_on: true, ..Default::default() };
        let mut ui = crate::ui::Ui::new(&mut g, crate::ui::theme::Theme::new(dark, Color::rgb(0x0067C0)), 1.0, &inp);
        crate::ui::view::build(&mut app, &mut ui, (0.0, 0.0));
        g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}

// ---------------------------------------------------------------- changed lines, matching lines, tabs, words

#[test]
fn changed_lines_follow_edits_saves_and_undo() {
    let dir = tmp("changes");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.txt", "one\ntwo\nthree\nfour\n", &h);
    let look = |app: &mut App| {
        let d = app.doc_mut();
        d.ensure_changes(true);
        (d.unsaved.lines.clone(), d.since_opened.lines.clone())
    };
    assert_eq!(look(&mut app), (vec![], vec![]));
    app.doc_mut().buf.set_caret(4);
    type_text(&mut app, "X", &h);
    assert_eq!(look(&mut app), (vec![(1, 2)], vec![(1, 2)]));
    app.dispatch(Command::Undo, &h);
    assert_eq!(look(&mut app), (vec![], vec![]), "undone, nothing is changed");
    app.dispatch(Command::Redo, &h);
    assert!(app.save_doc(0, false, &h));
    assert_eq!(look(&mut app), (vec![], vec![(1, 2)]), "saved, but changed since it was opened");
    app.dispatch(Command::Undo, &h);
    assert_eq!(look(&mut app), (vec![(1, 2)], vec![]), "the file now has the other text");
    // A document without a file has nothing to compare with.
    app.dispatch(Command::New, &h);
    type_text(&mut app, "new\ntext", &h);
    assert_eq!(look(&mut app), (vec![], vec![]));
}

#[test]
fn recovered_text_is_compared_with_the_file() {
    let dir = tmp("changes-recovered");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.txt", "one\ntwo\n", &h);
    app.doc_mut().buf.set_caret(0);
    type_text(&mut app, "X", &h);
    app.toggle_pin(0);
    app.write_recovery(true);
    let mut again = app_in(&dir);
    again.restore_session(&h);
    let d = again.doc_mut();
    assert!(d.is_modified() && d.pinned);
    d.ensure_changes(true);
    assert_eq!(d.unsaved.lines, [(0, 1)]);
}

#[test]
fn only_matching_lines() {
    let dir = tmp("only");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.log", "ok 1\nerror 2\nok 3\nerror 4\nok 5\nerror 6", &h);
    app.dispatch(Command::OnlyMatches, &h);
    assert!(app.find.visible && app.find.only);
    app.find.find.set("error");
    app.find.invalidate();
    app.update_matches();
    assert_eq!(app.doc().only, Some(vec![1, 3, 5]));
    assert!(app.doc().is_hidden(0) && !app.doc().is_hidden(3));
    // The arrows go from one shown line to the next.
    app.focus = Focus::Editor;
    app.doc_mut().buf.set_caret(5);
    press(&mut app, Key::Down, &h);
    let line = |app: &App| app.doc().buf.line_of(app.doc().buf.primary_sel().head);
    assert_eq!(line(&app), 3);
    press(&mut app, Key::Up, &h);
    assert_eq!(line(&app), 1);
    // A line that stops matching while it is edited stays; a new one shows too.
    press(&mut app, Key::Home, &h);
    press(&mut app, Key::Delete, &h);
    app.update_matches();
    assert_eq!(app.doc().only, Some(vec![1, 3, 5]));
    press(&mut app, Key::Enter, &h);
    app.update_matches();
    assert_eq!(app.doc().only, Some(vec![2, 4, 6]));
    // No match, no lines; an empty search or closing the bar shows all.
    app.find.find.set("nothing");
    app.find.invalidate();
    app.update_matches();
    assert_eq!(app.doc().only, Some(vec![]));
    app.find.find.set("");
    app.find.invalidate();
    app.update_matches();
    assert_eq!(app.doc().only, None);
    app.find.find.set("error");
    app.find.invalidate();
    app.update_matches();
    app.close_find();
    assert!(app.doc().only.is_none() && !app.find.only);
}

fn names(app: &App) -> String {
    app.docs.iter().map(|d| d.display_name().trim_end_matches(".txt").to_string()).collect()
}

#[test]
fn tabs_are_pinned_and_moved() {
    let dir = tmp("tabs");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    for n in ["a", "b", "c", "d"] {
        open(&mut app, &dir, &format!("{n}.txt"), n, &h);
    }
    assert_eq!(names(&app), "abcd");
    app.activate(2);
    app.dispatch(Command::PinTab, &h);
    assert_eq!((names(&app).as_str(), app.active), ("cabd", 0));
    app.dispatch(Command::MoveTabRight, &h);
    assert_eq!(names(&app), "cabd", "a pinned tab stays with the pinned ones");
    app.activate(3);
    app.dispatch(Command::MoveTabLeft, &h);
    assert_eq!((names(&app).as_str(), app.active), ("cadb", 2));
    // Dragged past the middle of its neighbours, and no further than the pinned one.
    let spans = |app: &mut App| app.tab_spans = (0..4).map(|i| (i, i as f32 * 100.0, i as f32 * 100.0 + 98.0)).collect();
    spans(&mut app);
    assert!(!app.drag_tab(160.0));
    assert!(app.drag_tab(140.0));
    assert_eq!((names(&app).as_str(), app.active), ("cdab", 1));
    spans(&mut app);
    assert!(!app.drag_tab(5.0));
    // A file opened from the pinned tab goes after the pinned ones.
    app.activate(0);
    open(&mut app, &dir, "e.txt", "e", &h);
    assert_eq!(names(&app), "cedab");
    app.dispatch(Command::CloseOthers, &h);
    assert_eq!(names(&app), "ce");
    app.dispatch(Command::CloseAll, &h);
    assert_eq!(names(&app), "c");
    app.dispatch(Command::CloseAll, &h);
    assert_eq!(names(&app), "c");
    app.dispatch(Command::PinTab, &h);
    app.dispatch(Command::CloseAll, &h);
    assert!(app.docs.len() == 1 && app.docs[0].is_pristine());
}

#[test]
fn words_are_completed() {
    let dir = tmp("words");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.rs", "let counter = 1;\nlet country = 2;\n", &h);
    let end = app.doc().buf.len();
    app.doc_mut().buf.set_caret(end);
    keys(&mut app, "co", &h);
    assert!(app.suggestions().is_none(), "two letters are too few");
    keys(&mut app, "u", &h);
    assert_eq!(app.suggestions().unwrap().words, ["country", "counter"]);
    // Enter is a new line until a word is picked with the arrows.
    press(&mut app, Key::Down, &h);
    press(&mut app, Key::Enter, &h);
    assert!(text(&app).ends_with("2;\ncounter"), "{}", text(&app));
    app.dispatch(Command::Undo, &h);
    assert!(text(&app).ends_with("2;\ncou"));
    // Asked for, a single word is written at once; Enter alone never takes an unasked one.
    keys(&mut app, "nte", &h);
    app.key(&KeyInput { key: Key::Char(' '), ctrl: true, shift: false, alt: false, text: None }, &h);
    assert!(text(&app).ends_with("2;\ncounter"), "{}", text(&app));
    press(&mut app, Key::Enter, &h);
    keys(&mut app, "cou", &h);
    press(&mut app, Key::Enter, &h);
    assert!(text(&app).ends_with("counter\ncou\n"), "{}", text(&app));
    keys(&mut app, "cou", &h);
    press(&mut app, Key::Escape, &h);
    assert!(app.suggestions().is_none());
    // Not in comments, in prose, nor when turned off; the command works anyway.
    press(&mut app, Key::Enter, &h);
    keys(&mut app, "// cou", &h);
    assert!(app.suggestions().is_none());
    app.dispatch(Command::CompleteWord, &h);
    assert!(app.suggestions().is_some());
    open(&mut app, &dir, "b.txt", "country\n", &h);
    keys(&mut app, "cou", &h);
    assert!(app.suggestions().is_none());
}

// ---------------------------------------------------------------- replace in files

fn wait_files(app: &mut App) {
    let t = std::time::Instant::now();
    while app.fif_running() {
        app.pump();
        assert!(t.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn replace_in_files() {
    let dir = tmp("replace-files");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let h = MockHost::default();
    let mut app = app_in(&dir);
    std::fs::write(src.join("crlf.txt"), "cat\r\nn\u{00E3}o cat\r\n").unwrap();
    std::fs::write(src.join("mixed.txt"), "cat\r\ncat\n").unwrap();
    std::fs::write(src.join("none.txt"), "dog\n").unwrap();
    let tab = open(&mut app, &src, "open.txt", "a cat\n", &h);
    type_text(&mut app, "my cat, ", &h);
    app.dispatch(Command::New, &h);
    app.dispatch(Command::ReplaceInFiles, &h);
    app.fif.query.set("cat");
    app.fif.dir.set(&src.to_string_lossy());
    app.fif.filter.set("");
    app.fif.replace.set("bird");
    // First it only searches, so that the user sees what is found.
    app.replace_in_files(&h);
    wait_files(&mut app);
    assert_eq!(app.results.as_ref().unwrap().items.len(), 5);
    h.confirm_next(false);
    app.replace_in_files(&h);
    assert!(!app.fif_running());
    // Something else typed in the form: the list is no longer of that.
    app.fif.query.set("dog");
    app.replace_in_files(&h);
    wait_files(&mut app);
    app.fif.query.set("cat");
    app.replace_in_files(&h);
    wait_files(&mut app);
    assert_eq!(std::fs::read_to_string(src.join("crlf.txt")).unwrap(), "cat\r\nn\u{00E3}o cat\r\n");
    h.confirm_next(true);
    app.replace_in_files(&h);
    wait_files(&mut app);
    let read = |n: &str| std::fs::read_to_string(src.join(n)).unwrap();
    assert_eq!(read("crlf.txt"), "bird\r\nn\u{00E3}o bird\r\n");
    assert_eq!(read("mixed.txt"), "cat\r\ncat\n");
    // The open file changed in its tab only, with what was typed there, and can be undone.
    assert_eq!(read("open.txt"), "a cat\n");
    let i = app.docs.iter().position(|d| d.path.as_deref() == Some(&tab)).unwrap();
    assert_eq!(app.docs[i].buf.text.to_string(), "my bird, a bird\n");
    assert!(app.docs[i].is_modified() && app.active != i);
    app.activate(i);
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), "my cat, a cat\n");
    // The file left alone is first, and a copy of the changed one was kept.
    let r = app.results.as_ref().unwrap();
    assert_eq!(r.items.len(), 3);
    assert!(r.items[0].path.as_ref().unwrap().ends_with("mixed.txt"), "{:?}", r.items);
    let snaps = session::list_snapshots(&app.location, &src.join("crlf.txt"));
    assert_eq!(snaps.len(), 1);
    assert_eq!(std::fs::read_to_string(&snaps[0].0).unwrap(), "cat\r\nn\u{00E3}o cat\r\n");
}

/// The same for pinned tabs, changed lines, suggestions, matching lines and replace in files:
/// `cargo test -p rpad editing_picture -- --ignored` → `target/screens/edit-*.png`.
#[test]
#[ignore]
fn editing_picture() {
    use crate::ui::gfx::{Color, Gfx};
    let Ok(mut g) = Gfx::new() else { return };
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tmp("picture2");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "notes.md", "# Notes\n", &h);
    app.toggle_pin(0);
    let code = "fn total(items: &[Item]) -> u32 {\n    let mut total = 0;\n    for item in items {\n        total += item.price;\n    }\n    total\n}\n";
    open(&mut app, &dir, "cart.rs", &code.repeat(6), &h);
    let at = code.len();
    app.doc_mut().buf.set_caret(at);
    type_text(&mut app, "// saved\n", &h);
    app.save_doc(app.active, false, &h);
    app.edit(|b| b.apply(vec![crate::doc::Edit::new(0, 34, String::new())], crate::doc::After::Map, crate::doc::Kind::Other));
    let p = app.doc().buf.text.to_string().find("    }\n").unwrap();
    app.doc_mut().buf.set_caret(p);
    keys(&mut app, "tot", &h);
    for (name, dark) in [("edit-dark", true), ("edit-light", false), ("edit-only", true), ("edit-files", false), ("edit-files-done", true)]
    {
        match name {
            "edit-only" => {
                app.dispatch(Command::OnlyMatches, &h);
                app.find.find.set("total");
                app.find.invalidate();
            }
            "edit-files" => {
                app.close_find();
                app.dispatch(Command::ReplaceInFiles, &h);
                app.fif.query.set("total");
                app.fif.replace.set("sum");
                app.fif.dir.set(&dir.to_string_lossy());
                app.fif.filter.set("*.rs");
                std::fs::write(dir.join("other.rs"), code).unwrap();
                std::fs::write(dir.join("mixed.rs"), "total\r\ntotal\n").unwrap();
                app.replace_in_files(&h);
                wait_files(&mut app);
            }
            "edit-files-done" => {
                h.confirm_next(true);
                app.replace_in_files(&h);
                wait_files(&mut app);
            }
            _ => {}
        }
        g.resize(1000, 600);
        let inp = crate::ui::Input { caret_on: true, ..Default::default() };
        let mut ui = crate::ui::Ui::new(&mut g, crate::ui::theme::Theme::new(dark, Color::rgb(0x0067C0)), 1.0, &inp);
        crate::ui::view::build(&mut app, &mut ui, (0.0, 0.0));
        drop(ui);
        g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}

// ---------------------------------------------------------------- small tools, shortcuts, macros, two views

fn key_with(app: &mut App, keys: &str, h: &dyn Host) {
    let c = super::keys::read_chord_any(keys).unwrap();
    let key = Key::from_chord_name(&c.key).unwrap();
    app.key(&KeyInput { key, ctrl: c.ctrl, shift: c.shift, alt: c.alt, text: None }, h);
}

#[test]
fn json_guid_hash_and_columns() {
    let dir = tmp("small");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "x\n{\"a\":[1]}", &h);
    app.doc_mut().buf.set_sels(vec![Sel::new(2, 11)], 0);
    app.dispatch(Command::JsonFormat, &h);
    assert_eq!(text(&app), "x\n{\n    \"a\": [\n        1\n    ]\n}");
    app.dispatch(Command::JsonMinify, &h);
    assert_eq!(text(&app), "x\n{\"a\":[1]}");
    app.doc_mut().buf.set_caret(0);
    app.dispatch(Command::JsonFormat, &h);
    assert_eq!(h.errors.borrow().len(), 1);
    assert_eq!(text(&app), "x\n{\"a\":[1]}");

    let mut app = app_in(&dir);
    type_text(&mut app, "a\nb", &h);
    app.doc_mut().buf.set_sels(vec![Sel::new(0, 1), Sel::new(2, 3)], 0);
    app.dispatch(Command::InsertGuid, &h);
    let t = text(&app);
    let ids: Vec<&str> = t.lines().collect();
    assert!(ids.len() == 2 && ids[0] != ids[1]);
    for g in ids {
        assert!(g.len() == 36 && g.as_bytes()[14] == b'4' && g.chars().all(|c| c == '-' || c.is_ascii_hexdigit()), "{g}");
    }

    let mut app = app_in(&dir);
    app.doc_mut().eol = Eol::CrLf;
    type_text(&mut app, "abc\n", &h);
    app.doc_mut().buf.set_sels(vec![Sel::new(0, 3)], 0);
    app.dispatch(Command::Sha256, &h);
    assert_eq!(h.clipboard_get().unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    app.doc_mut().buf.set_caret(0);
    app.dispatch(Command::Sha256, &h);
    assert_eq!(h.clipboard_get().unwrap(), rt_core::sha256::hex(b"abc\r\n"), "the document as it would be saved");

    app.edit(|b| b.replace_all_text("a = 1\nbbb = 2"));
    app.doc_mut().buf.set_caret(0);
    app.dispatch(Command::AlignColumns, &h);
    app.text_input("=", &h);
    press(&mut app, Key::Enter, &h);
    assert_eq!(text(&app), "a   = 1\nbbb = 2");
}

#[test]
fn shortcuts_change_when_their_file_is_saved() {
    let dir = tmp("shortcuts");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    app.dispatch(Command::EditShortcuts, &h);
    assert!(text(&app).contains("DeleteLine") && app.doc().display_name() == "shortcuts.txt");
    type_text(&mut app, "Ctrl+K = DeleteLine\nCtrl+D =\n", &h);
    app.dispatch(Command::Save, &h);
    assert!(h.infos.borrow().is_empty(), "{:?}", h.infos.borrow());
    assert_eq!(super::commands::shortcut(Command::DeleteLine), Some("Ctrl+K"));
    assert!(super::shortcuts_text().contains("Ctrl+K, Ctrl+Shift+K"));
    app.new_doc();
    type_text(&mut app, "one\ntwo", &h);
    key_with(&mut app, "Ctrl+D", &h);
    assert_eq!(text(&app), "one\ntwo");
    key_with(&mut app, "Ctrl+K", &h);
    assert_eq!(text(&app), "one");
    app.activate(0);
    type_text(&mut app, "Ctrl+J = Nonsense\n", &h);
    app.dispatch(Command::Save, &h);
    assert!(h.infos.borrow()[0].contains("Nonsense"));
    super::keys::install(Vec::new(), None);
}

#[test]
fn macros_record_play_and_are_kept() {
    let dir = tmp("macros");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "a\nb\nc\nd", &h);
    app.doc_mut().buf.set_caret(0);
    key_with(&mut app, "Ctrl+Shift+R", &h);
    keys(&mut app, "- (", &h);
    key_with(&mut app, "Delete", &h);
    key_with(&mut app, "End", &h);
    key_with(&mut app, "Down", &h);
    key_with(&mut app, "Home", &h);
    key_with(&mut app, "Ctrl+Shift+R", &h);
    assert_eq!(app.macros.last.len(), 5, "{:?}", app.macros.last);
    let after = text(&app);
    let before = app.doc().buf.undo_steps();
    app.dispatch(Command::MacroPlay, &h);
    let first = after.lines().next().unwrap().to_string();
    assert_eq!(text(&app).lines().nth(1), Some(first.as_str()));
    assert_eq!(app.doc().buf.undo_steps(), before + 1, "one step to undo");
    app.dispatch(Command::Undo, &h);
    assert_eq!(text(&app), after);
    app.dispatch(Command::Redo, &h);
    // Until the end of the document.
    app.dispatch(Command::MacroPlayMany, &h);
    press(&mut app, Key::Enter, &h);
    assert_eq!(text(&app).lines().filter(|l| l.starts_with("- ")).count(), 4, "{}", text(&app));
    app.dispatch(Command::Undo, &h);
    // Kept by name, and played again from the file.
    app.dispatch(Command::MacroSave, &h);
    app.text_input("Dash", &h);
    press(&mut app, Key::Enter, &h);
    assert_eq!(super::keys::macro_names(), ["Dash"]);
    app.macros.last.clear();
    app.new_doc();
    app.dispatch(Command::MacroSaved(0), &h);
    assert!(text(&app).starts_with("- ("));
    assert!(h.errors.borrow().is_empty());
    super::keys::install(Vec::new(), None);
}

#[test]
fn a_macro_with_a_search_ends_when_it_starts_over_or_asks() {
    let dir = tmp("macrofind");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "x1 x2 x3 end", &h);
    app.doc_mut().buf.set_caret(0);
    app.find.find.set("x");
    app.dispatch(Command::MacroRecord, &h);
    app.dispatch(Command::FindNext, &h);
    app.text_input("y", &h);
    app.dispatch(Command::MacroRecord, &h);
    app.dispatch(Command::MacroPlayMany, &h);
    app.text_input("50", &h);
    press(&mut app, Key::Enter, &h);
    assert_eq!(text(&app), "y1 y2 y3 end");
    assert!(app.toast.as_ref().unwrap().0.contains("2 time"), "{:?}", app.toast);
    // A step that would ask: the macro ends and nothing is asked.
    app.macros.last = vec![super::macros::Step::Run(Command::CloseTab), super::macros::Step::Text("no".into())];
    app.dispatch(Command::MacroPlay, &h);
    assert_eq!(text(&app), "y1 y2 y3 end");
    assert!(h.asked.borrow().is_empty());
}

#[test]
fn a_macro_goes_through_boxes_but_not_the_command_palette() {
    let dir = tmp("macropalette");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    type_text(&mut app, "b\na\nc", &h);
    app.dispatch(Command::MacroRecord, &h);
    key_with(&mut app, "Ctrl+Shift+P", &h);
    app.text_input("sort ascending", &h);
    press(&mut app, Key::Enter, &h);
    key_with(&mut app, "Ctrl+G", &h);
    app.text_input("2", &h);
    press(&mut app, Key::Enter, &h);
    app.dispatch(Command::MacroRecord, &h);
    use super::macros::Step;
    assert!(matches!(
        &app.macros.last[..],
        [Step::Run(Command::SortAsc), Step::Run(Command::GotoLine), Step::Text(_), Step::Key(KeyInput { key: Key::Enter, .. })]
    ));
    app.edit(|b| b.replace_all_text("3\n2\n1"));
    app.dispatch(Command::MacroPlay, &h);
    assert_eq!((text(&app).as_str(), app.doc().buf.primary_sel().head), ("1\n2\n3", 2));
}

#[test]
fn two_views_keep_their_own_place() {
    let dir = tmp("split");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let lines: String = (0..100).map(|i| format!("line {i}\n")).collect();
    open(&mut app, &dir, "a.txt", &lines, &h);
    app.goto_line(80, None);
    app.doc_mut().top = 75;
    app.dispatch(Command::SplitSide, &h);
    assert!(app.checked(Command::SplitSide) && !app.checked(Command::SplitStacked));
    app.goto_line(0, None);
    app.doc_mut().top = 0;
    // Typing above moves the other view's text along; drawing the other view does not cut the typing in steps.
    let steps = app.doc().buf.undo_steps();
    for c in ["n", "e", "w"] {
        app.text_input(c, &h);
        app.in_other_pane(|a| assert_eq!(a.doc().buf.line_text(a.doc().top), "line 75"));
    }
    assert_eq!(app.doc().buf.undo_steps(), steps + 1);
    press(&mut app, Key::Enter, &h);
    app.switch_pane();
    let d = app.doc();
    assert_eq!((d.top, d.buf.line_of(d.buf.primary_sel().head)), (76, 81));
    // Another document here; the other view keeps the first.
    open(&mut app, &dir, "b.txt", "bbb", &h);
    app.in_other_pane(|a| assert_eq!((a.doc().display_name(), a.doc().top), ("a.txt".to_string(), 0)));
    assert_eq!(app.doc().display_name(), "b.txt");
    app.in_other_pane(|a| a.scroll_rows(5));
    app.switch_pane();
    assert_eq!((app.doc().display_name(), app.doc().top), ("a.txt".to_string(), 5));
    // Closing what the other view shows leaves it with this document.
    let b = app.docs.iter().position(|d| d.display_name() == "b.txt").unwrap();
    app.close_doc(b, &h);
    app.switch_pane();
    assert_eq!(app.doc().display_name(), "a.txt");
    app.dispatch(Command::SplitStacked, &h);
    assert!(app.checked(Command::SplitStacked));
    app.dispatch(Command::SplitStacked, &h);
    assert!(app.split.is_none() && app.docs.iter().all(|d| d.buf.pins.is_empty()));
}

#[test]
#[ignore]
fn split_picture() {
    use crate::ui::gfx::{Color, Gfx};
    let Ok(mut g) = Gfx::new() else { return };
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tmp("picture3");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    let code = "class Cart\n  def total(items)\n    items.each do |i|\n      if i.ok?\n        sum += i.price\n\n        log(i)\n      end\n    end\n  end\nend\n\n";
    open(&mut app, &dir, "cart.rb", &code.repeat(8), &h);
    app.goto_line(4, Some(10));
    for (name, dark) in [("split-one", false), ("split-side", true), ("split-docs", false), ("split-stacked", true)] {
        match name {
            "split-side" => app.dispatch(Command::SplitSide, &h),
            "split-docs" => drop(open(
                &mut app,
                &dir,
                "index.php",
                "<h1>List</h1>\n<?php\n// all\nforeach ($items as $i) {\n    if ($i->ok) {\n        echo \"<b>{$i->name}</b>\";\n    }\n}\n?>\n<p>End</p>\n",
                &h,
            )),
            "split-stacked" => {
                app.dispatch(Command::SplitStacked, &h);
                app.drag_split(0.0, 200.0);
                app.switch_pane();
            }
            _ => {}
        }
        g.resize(1000, 560);
        let inp = crate::ui::Input { caret_on: true, ..Default::default() };
        let mut ui = crate::ui::Ui::new(&mut g, crate::ui::theme::Theme::new(dark, Color::rgb(0x0067C0)), 1.0, &inp);
        crate::ui::view::build(&mut app, &mut ui, (0.0, 0.0));
        g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn a_macro_until_the_end_takes_the_last_line_once() {
    use super::macros::Step;
    let dir = tmp("macroend");
    let h = MockHost::default();
    let key = |key| Step::Key(KeyInput { key, ctrl: false, shift: false, alt: false, text: None });
    let end = vec![key(Key::End), Step::Text(";".into()), key(Key::Down)];
    let start = vec![key(Key::Home), Step::Text("-".into()), key(Key::Down)];
    for (steps, before, after) in [
        (&end, "a\nb\nc", "a;\nb;\nc;"),
        (&end, "a\nb\n", "a;\nb;\n"),
        (&end, "aaa\nb", "aaa;\nb;"),
        (&end, "a", "a;"),
        (&start, "a\nb\nc", "-a\n-b\n-c"),
        (&start, "a\nbbb\n", "-a\n-bbb\n"),
    ] {
        let mut app = app_in(&dir);
        app.edit(|b| b.replace_all_text(before));
        app.doc_mut().buf.set_caret(0);
        app.macros.last = steps.clone();
        app.dispatch(Command::MacroPlayMany, &h);
        press(&mut app, Key::Enter, &h);
        assert_eq!(text(&app), after, "{before:?}");
    }
}

#[test]
fn a_macro_is_one_step_to_undo_in_every_document() {
    use super::macros::Step;
    let dir = tmp("macrodocs");
    let h = MockHost::default();
    let mut app = app_in(&dir);
    open(&mut app, &dir, "a.txt", "a", &h);
    open(&mut app, &dir, "b.txt", "b", &h);
    let run = Step::Run;
    app.macros.last = vec![
        run(Command::Duplicate),
        Step::Text("x".into()),
        run(Command::NextTab),
        run(Command::Duplicate),
        Step::Text("y".into()),
        run(Command::Duplicate),
        run(Command::NextTab),
    ];
    let before: Vec<(String, usize)> = app.docs.iter().map(|d| (d.buf.text.to_string(), d.buf.undo_steps())).collect();
    app.dispatch(Command::MacroPlay, &h);
    let mut changed = 0;
    for (i, (was, steps)) in before.iter().enumerate() {
        if app.docs[i].buf.text == was.as_str() {
            continue;
        }
        changed += 1;
        assert_eq!(app.docs[i].buf.undo_steps(), steps + 1);
        app.activate(i);
        app.dispatch(Command::Undo, &h);
        assert_eq!(text(&app), *was);
    }
    assert_eq!(changed, 2);
}
