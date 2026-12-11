use super::*;
use std::collections::BTreeSet;

/// Starts recording untranslated lookups on this thread, and returns the
/// ones recorded so far.
fn take_misses() -> BTreeSet<String> {
    let misses = core::take_misses();
    core::record_misses(true);
    misses
}

/// Whether rkeys's table or the common one translates `key`.
fn has_key(key: &str) -> bool {
    install();
    core::has_key(key)
}

#[test]
fn table_rows_are_well_formed() {
    let problems = core::check_table(TABLE.text(), '\t');
    assert!(problems.is_empty(), "{problems:#?}");
    let rows = TABLE.text().lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).count();
    assert!(rows > 60);
}

#[test]
fn lookups_and_fallbacks() {
    assert_eq!(tr_in(Lang::PtPT, "Macros paused."), "Macros em pausa.");
    assert_eq!(tr_in(Lang::EnGB, "Maximized only"), "Maximised only");
    assert_eq!(tr_in(Lang::EnGB, "Key"), "Key");
    assert_eq!(tr_in(Lang::FrFR, "zzz unknown"), "zzz unknown");
    set_lang(Lang::EsES);
    assert_eq!(tf("{} macros", &["3"]), "3 macros");
    set_lang(Lang::EnUS);
}

/// Every key and window state has a row.
#[test]
fn keys_and_rules_have_translations() {
    let keys =
        crate::keys::TRIGGERS.iter().map(|k| k.label).filter(|l| !(l.starts_with('F') && l[1..].chars().all(|c| c.is_ascii_digit())));
    let rules = crate::macros::Rule::ALL.iter().map(|r| r.label_key());
    let missing: BTreeSet<&str> = keys.chain(rules).filter(|k| !has_key(k)).collect();
    assert!(missing.is_empty(), "untranslated: {missing:#?}");
}

fn rust_literal(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'u' => {
                    let hex: String = it.by_ref().skip(1).take_while(|c| *c != '}').collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// Every literal passed to tr()/tf() has a row in the table.
#[test]
fn source_strings_have_translations() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![root];
    let mut missing = Vec::new();
    let mut found = 0;
    while let Some(p) = files.pop() {
        if p.is_dir() {
            files.extend(std::fs::read_dir(&p).unwrap().flatten().map(|e| e.path()));
            continue;
        }
        if p.extension().is_none_or(|e| e != "rs") || p.file_name().is_some_and(|n| n == "tests.rs") {
            continue;
        }
        let full = std::fs::read_to_string(&p).unwrap();
        let src = full.split("#[cfg(test)]").next().unwrap_or("");
        for call in ["tr(\"", "tf(\"", "tf(\n                    \"", "tf(\n                \""] {
            let mut rest = src;
            while let Some(i) = rest.find(call) {
                let start = src.len() - rest.len() + i;
                let after = &rest[i + call.len()..];
                rest = after;
                if start > 0 && (src.as_bytes()[start - 1].is_ascii_alphanumeric() || src.as_bytes()[start - 1] == b'_') {
                    continue;
                }
                if let Some(lit) = rust_literal(after) {
                    found += 1;
                    if !has_key(&lit) {
                        missing.push(format!("{}: {lit:?}", p.display()));
                    }
                }
            }
        }
    }
    assert!(found > 40, "only {found} strings found");
    assert!(missing.is_empty(), "untranslated strings:\n{}", missing.join("\n"));
}

/// All command labels and menu titles are translated.
#[test]
fn commands_and_menus_have_translations() {
    use crate::commands::{menu_tree_for, M};
    fn walk(items: &[M], out: &mut Vec<String>) {
        for it in items {
            match it {
                M::Item(c) => {
                    if let Ok(k) = c.label_key() {
                        out.push(k.to_string());
                    }
                }
                M::Sub(t, children) => {
                    out.push(t.to_string());
                    walk(children, out);
                }
                _ => {}
            }
        }
    }
    let mut keys = Vec::new();
    for (title, items) in menu_tree_for(false).into_iter().chain(menu_tree_for(true)) {
        keys.push(title.to_string());
        walk(&items, &mut keys);
    }
    let missing: BTreeSet<String> = keys.into_iter().filter(|k| !has_key(k)).collect();
    assert!(missing.is_empty(), "untranslated menu strings: {missing:?}");
}

/// Within each menu, no two items share an access key, in any language.
#[test]
fn access_keys_differ_within_each_menu() {
    use crate::commands::menu_tree_for;
    install();
    for admin in [false, true] {
        let problems = rt_core::menu::access_key_clashes(&menu_tree_for(admin), &[]);
        assert!(problems.is_empty(), "admin {admin}: {problems:#?}");
    }
}

/// Draws the window in every language, in each of its states; any string
/// looked up without a translation fails.
#[test]
fn pages_render_fully_translated() {
    use crate::ui::gfx::{Gfx, Rect};
    use crate::ui::theme::Theme;
    let Ok(mut g) = Gfx::new() else { return };
    for l in Lang::ALL {
        set_lang(l);
        take_misses();
        let full = Rect::new(0.0, 0.0, 1100.0, 720.0);
        g.resize(1100, 720);
        let theme = Theme::new(false, None);
        let mut page = crate::page::tests::sample(&format!("lang-{}", l.tag()));
        page.note = None;
        for m in 0..3 {
            page.select_macro(Some(m));
            page.render(&mut g, full, &theme, 1.0);
        }
        page.paused = true;
        page.fired("rpad", 9, crate::page::Typed::Done);
        page.fired("rpad", 27, crate::page::Typed::Stopped);
        page.fired("rpad", 27, crate::page::Typed::NoList("frases".into()));
        page.select_macro(None);
        page.render(&mut g, full, &theme, 1.0);
        page.add_program();
        page.render(&mut g, full, &theme, 1.0);
        page.event(crate::page::Event::Candidates(1, Vec::new()));
        page.render(&mut g, full, &theme, 1.0);
        let list = vec![crate::picker::Candidate { name: "x".into(), path: "C:\\x.exe".into(), locked: true }];
        page.event(crate::page::Event::Candidates(1, list));
        page.render(&mut g, full, &theme, 1.0);
        page.picking = None;
        page.remove_program(&mut AlwaysNo);
        page.table.programs.clear();
        page.select_program(None);
        page.render(&mut g, full, &theme, 1.0);
        page.new_macro();
        let _ = crate::page::shortcuts_text();
        let _ = crate::page::syntax_text();
        for t in 0..crate::keys::TRIGGERS.len() {
            let _ = crate::keys::label(t as u8);
        }
        for e in ["CTRL+XYZ", "\"x", "WAIT", "<x", "<a:b>"] {
            let _ = crate::sequence::parse(e).unwrap_err().message();
        }
        let misses: Vec<String> =
            take_misses().into_iter().filter(|m| m.chars().any(|c| c.is_alphabetic()) && !m.contains(":\\") && m != "x").collect();
        assert!(misses.is_empty(), "untranslated at run time in {}: {misses:#?}", l.tag());
    }
    set_lang(Lang::EnUS);
}

struct AlwaysNo;
impl rt_ui::page::Dialogs for AlwaysNo {
    fn confirm(&mut self, _: &str, _: &str) -> bool {
        false
    }
    fn pick_folder(&mut self, _: &str) -> Option<std::path::PathBuf> {
        None
    }
    fn save_file(&mut self, _: &str, _: (&str, &str), _: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        None
    }
}
