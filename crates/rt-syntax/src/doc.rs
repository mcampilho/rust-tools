//! Line lexers for documentation, data and log formats that have no code grammar: reStructuredText, AsciiDoc, LaTeX,
//! subtitles (SRT, WebVTT), iCalendar and vCard, RTF, logs and CSV. Each line stands alone (no state carried over).

use crate::lang::Lang;
use crate::lexer::{Span, Tok};

fn push(out: &mut Vec<Span>, start: usize, end: usize, tok: Tok) {
    if end > start {
        out.push(Span { start, end, tok });
    }
}

fn char_len(s: &str) -> usize {
    s.chars().next().map_or(1, char::len_utf8)
}

pub fn lex(lang: Lang, line: &str, out: &mut Vec<Span>) {
    match lang {
        Lang::Rst => rst(line, out),
        Lang::AsciiDoc => asciidoc(line, out),
        Lang::Tex => tex(line, out),
        Lang::Subtitles => subtitles(line, out),
        Lang::Card => card(line, out),
        Lang::Rtf => rtf(line, out),
        Lang::Log => log(line, out),
        Lang::Csv => csv(line, out),
        _ => {}
    }
}

/// Inline spans shared by the markup languages: `code`, `*emphasis*`, `**strong**`, URLs.
fn inline(line: &str, from: usize, out: &mut Vec<Span>, code: &str, strong: &str, emph: &str) {
    let mut i = from;
    while i < line.len() {
        let rest = &line[i..];
        let mut hit = None;
        for (delim, tok) in [(code, Tok::Code), (strong, Tok::Strong), (emph, Tok::Emphasis)] {
            if delim.is_empty() || !rest.starts_with(delim) {
                continue;
            }
            let body = &rest[delim.len()..];
            if body.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some(p) = body.find(delim) {
                if p > 0 {
                    hit = Some((delim.len() * 2 + p, tok));
                    break;
                }
            }
        }
        if hit.is_none() && (rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("mailto:")) {
            let n = rest.find(|c: char| c.is_whitespace() || matches!(c, '>' | ')' | '[' | '"')).unwrap_or(rest.len());
            hit = Some((n, Tok::Link));
        }
        match hit {
            Some((n, tok)) => {
                push(out, i, i + n, tok);
                i += n;
            }
            None => i += char_len(rest),
        }
    }
}

fn underline(t: &str) -> bool {
    let mut it = t.chars();
    match it.next() {
        Some(c) if t.len() >= 3 && "=-`:'\"~^_*+#<>.".contains(c) => it.all(|x| x == c),
        _ => false,
    }
}

fn rst(line: &str, out: &mut Vec<Span>) {
    let t = line.trim_end();
    let body = t.trim_start();
    let indent = t.len() - body.len();
    if indent == 0 && underline(body) {
        push(out, 0, t.len(), Tok::Heading);
        return;
    }
    if let Some(r) = body.strip_prefix(".. ").or_else(|| (body == "..").then_some("")) {
        let at = indent + 3.min(body.len());
        match r.find("::") {
            Some(p) if !r[..p].contains(' ') || r[..p].starts_with('|') => {
                push(out, indent, at + p + 2, Tok::Keyword);
                push(out, at + p + 2, t.len(), Tok::String);
            }
            _ if r.starts_with('_') || r.starts_with('[') => push(out, indent, t.len(), Tok::Link),
            _ => push(out, indent, t.len(), Tok::Comment),
        }
        return;
    }
    let mut i = indent;
    if let Some(field) = body.strip_prefix(':') {
        if let Some(p) = field.find(':') {
            if p > 0 && !field[..p].contains(['\t', '\n']) {
                push(out, indent, indent + p + 2, Tok::Key);
                i = indent + p + 2;
            }
        }
    } else if body.starts_with("- ") || body.starts_with("* ") || body.starts_with("+ ") {
        push(out, indent, indent + 1, Tok::Keyword);
        i = indent + 1;
    } else {
        let n = body.chars().take_while(char::is_ascii_digit).count();
        let rest = &body[n..];
        if (n > 0 || body.starts_with('#')) && (rest.starts_with(". ") || rest.starts_with(") ")) || body.starts_with("#. ") {
            let m = if n > 0 { n + 1 } else { 2 };
            push(out, indent, indent + m, Tok::Keyword);
            i = indent + m;
        }
    }
    inline(line, i, out, "``", "**", "*");
    // Roles, :ref:`x`, and links `text <url>`_.
    let b = line.as_bytes();
    let mut j = i;
    while j < line.len() {
        if line[j..].starts_with("``") {
            j += 2 + line[j + 2..].find("``").map_or(line.len() - j - 2, |p| p + 2);
            continue;
        }
        if b[j] == b'`' {
            if let Some(p) = line[j + 1..].find('`') {
                let mut end = j + 1 + p + 1;
                if line[end..].starts_with('_') {
                    end += if line[end..].starts_with("__") { 2 } else { 1 };
                }
                // A link wins over the spans inside it (a URL in `text <url>`_).
                if !out.iter().any(|s| s.start <= j && end <= s.end) {
                    out.retain(|s| s.end <= j || s.start >= end);
                    push(out, j, end, Tok::Link);
                }
                j = end;
                continue;
            }
        }
        j += char_len(&line[j..]);
    }
    out.sort_by_key(|s| s.start);
}

fn asciidoc(line: &str, out: &mut Vec<Span>) {
    let t = line.trim_end();
    if t.is_empty() {
        return;
    }
    if t.starts_with("//") {
        push(out, 0, t.len(), Tok::Comment);
        return;
    }
    let eq = t.chars().take_while(|c| *c == '=').count();
    if (1..=6).contains(&eq) && t[eq..].starts_with(' ') {
        push(out, 0, t.len(), Tok::Heading);
        return;
    }
    if t.len() >= 4 && ["----", "....", "====", "****", "____", "++++", "////", "|==="].iter().any(|d| t.starts_with(d)) {
        push(out, 0, t.len(), Tok::Meta);
        return;
    }
    if t.starts_with('[') && t.ends_with(']') {
        push(out, 0, t.len(), Tok::Attr);
        return;
    }
    if t.starts_with(':') {
        if let Some(p) = t.get(1..).and_then(|r| r.find(':')) {
            push(out, 0, p + 2, Tok::Key);
            return;
        }
    }
    let mut i = 0;
    for adm in ["NOTE:", "TIP:", "IMPORTANT:", "WARNING:", "CAUTION:"] {
        if t.starts_with(adm) {
            push(out, 0, adm.len(), Tok::Keyword);
            i = adm.len();
        }
    }
    let marks = t.chars().take_while(|c| matches!(c, '*' | '.' | '-')).count();
    if i == 0 && marks > 0 && t[marks..].starts_with(' ') {
        push(out, 0, marks, Tok::Keyword);
        i = marks;
    }
    inline(line, i, out, "`", "*", "_");
    for key in ["link:", "image:", "xref:", "include::", "image::"] {
        let mut from = 0;
        while let Some(p) = t[from..].find(key) {
            let s = from + p;
            let e = t[s..].find(']').map_or(t.len(), |q| s + q + 1);
            if !out.iter().any(|x| x.start <= s && s < x.end) {
                push(out, s, e, Tok::Link);
            }
            from = e.max(s + key.len());
        }
    }
    out.sort_by_key(|s| s.start);
}

fn tex(line: &str, out: &mut Vec<Span>) {
    let b = line.as_bytes();
    let mut i = 0;
    let heading = ["\\part", "\\chapter", "\\section", "\\subsection", "\\subsubsection", "\\paragraph", "\\title", "\\author"]
        .iter()
        .any(|h| line.trim_start().starts_with(h) && !line.trim_start()[h.len()..].starts_with(|c: char| c.is_ascii_alphabetic()));
    if heading {
        push(out, 0, line.trim_end().len(), Tok::Heading);
        return;
    }
    while i < line.len() {
        match b[i] {
            b'%' => {
                push(out, i, line.len(), Tok::Comment);
                return;
            }
            b'\\' => {
                let n = line[i + 1..].bytes().take_while(u8::is_ascii_alphabetic).count();
                let end = if n == 0 { i + 1 + line[i + 1..].chars().next().map_or(0, char::len_utf8) } else { i + 1 + n };
                let name = &line[i..end];
                push(out, i, end, Tok::Keyword);
                i = end;
                if (name == "\\begin" || name == "\\end") && line[i..].starts_with('{') {
                    if let Some(p) = line[i..].find('}') {
                        push(out, i + 1, i + p, Tok::Type);
                        i += p + 1;
                    }
                } else if matches!(
                    name,
                    "\\label" | "\\ref" | "\\cite" | "\\eqref" | "\\input" | "\\include" | "\\usepackage" | "\\documentclass"
                ) && line[i..].starts_with('{')
                {
                    if let Some(p) = line[i..].find('}') {
                        push(out, i + 1, i + p, Tok::String);
                        i += p + 1;
                    }
                }
            }
            b'$' => {
                let dbl = line[i..].starts_with("$$");
                let d = if dbl { 2 } else { 1 };
                match line[i + d..].find(if dbl { "$$" } else { "$" }) {
                    Some(p) => {
                        push(out, i, i + d + p + d, Tok::Code);
                        i += d + p + d;
                    }
                    None => i += d,
                }
            }
            _ => i += char_len(&line[i..]),
        }
    }
}

fn subtitles(line: &str, out: &mut Vec<Span>) {
    let t = line.trim_end();
    if t.is_empty() {
        return;
    }
    if t.starts_with("WEBVTT") || t.starts_with("STYLE") || t.starts_with("REGION") {
        push(out, 0, t.len(), Tok::Meta);
        return;
    }
    if t.starts_with("NOTE") {
        push(out, 0, t.len(), Tok::Comment);
        return;
    }
    if let Some(p) = t.find("-->") {
        let stamp = |s: &str| s.trim().chars().next().is_some_and(|c| c.is_ascii_digit());
        if stamp(&t[..p]) {
            let a = t[..p].trim_end().len();
            push(out, 0, a, Tok::Constant);
            push(out, p, p + 3, Tok::Punct);
            let rest = &t[p + 3..];
            let s = p + 3 + (rest.len() - rest.trim_start().len());
            let e = rest.trim_start().find(char::is_whitespace).map_or(t.len(), |q| s + q);
            push(out, s, e, Tok::Constant);
            push(out, e, t.len(), Tok::Attr);
            return;
        }
    }
    if t.bytes().all(|c| c.is_ascii_digit()) {
        push(out, 0, t.len(), Tok::Number);
        return;
    }
    let b = t.as_bytes();
    let mut i = 0;
    while i < t.len() {
        if b[i] == b'<' {
            if let Some(p) = t[i..].find('>') {
                push(out, i, i + p + 1, Tok::Tag);
                i += p + 1;
                continue;
            }
        }
        if b[i] == b'{' && t[i..].starts_with("{\\") {
            if let Some(p) = t[i..].find('}') {
                push(out, i, i + p + 1, Tok::Meta);
                i += p + 1;
                continue;
            }
        }
        i += char_len(&t[i..]);
    }
}

fn card(line: &str, out: &mut Vec<Span>) {
    if line.starts_with([' ', '\t']) {
        push(out, 0, line.len(), Tok::String);
        return;
    }
    let upper = line.to_ascii_uppercase();
    if upper.starts_with("BEGIN:") || upper.starts_with("END:") {
        push(out, 0, line.trim_end().len(), Tok::Keyword);
        return;
    }
    // NAME;PARAM=value;PARAM="v:w":value
    let b = line.as_bytes();
    let mut i = 0;
    let mut quoted = false;
    while i < line.len() && (quoted || !matches!(b[i], b':' | b';')) {
        quoted ^= b[i] == b'"';
        i += 1;
    }
    push(out, 0, i, Tok::Key);
    while i < line.len() && b[i] == b';' {
        let s = i + 1;
        let mut j = s;
        let mut q = false;
        while j < line.len() && (q || !matches!(b[j], b':' | b';')) {
            q ^= b[j] == b'"';
            j += 1;
        }
        match line[s..j].find('=') {
            Some(p) => {
                push(out, s, s + p, Tok::Attr);
                push(out, s + p + 1, j, Tok::Constant);
            }
            None => push(out, s, j, Tok::Attr),
        }
        i = j;
    }
    if i < line.len() {
        push(out, i, i + 1, Tok::Punct);
        let v = &line[i + 1..];
        let num = !v.is_empty()
            && v.chars().next().is_some_and(|c| c.is_ascii_digit())
            && v.chars().all(|c| c.is_ascii_digit() || "TZ:-+".contains(c));
        push(out, i + 1, line.len(), if num { Tok::Number } else { Tok::String });
    }
}

fn rtf(line: &str, out: &mut Vec<Span>) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        match b[i] {
            b'\\' => {
                let rest = &line[i + 1..];
                if let Some(hex) = rest.strip_prefix('\'') {
                    let n = hex.bytes().take_while(u8::is_ascii_hexdigit).count().min(2);
                    push(out, i, i + 2 + n, Tok::Entity);
                    i += 2 + n;
                } else if rest.starts_with(['\\', '{', '}']) {
                    push(out, i, i + 2, Tok::Entity);
                    i += 2;
                } else {
                    let n = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                    let mut e = i + 1 + if n > 0 { n } else { rest.chars().next().map_or(0, char::len_utf8) };
                    let digits = line[e..].bytes().take_while(|c| *c == b'-' || c.is_ascii_digit()).count();
                    push(out, i, e, Tok::Keyword);
                    if digits > 0 {
                        push(out, e, e + digits, Tok::Number);
                        e += digits;
                    }
                    i = e;
                }
            }
            b'{' | b'}' => {
                push(out, i, i + 1, Tok::Meta);
                i += 1;
            }
            _ => i += char_len(&line[i..]),
        }
    }
}

fn log(line: &str, out: &mut Vec<Span>) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        let c = b[i];
        let prev_word = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if c.is_ascii_digit() && !prev_word {
            let n = line[i..]
                .bytes()
                .take_while(|x| x.is_ascii_digit() || matches!(x, b'-' | b':' | b'.' | b'/' | b',' | b'T' | b'Z' | b'+'))
                .count();
            let word = &line[i..i + n];
            let stamp = word.len() >= 5 && (word.contains(':') || word.matches('-').count() >= 2 || word.matches('/').count() >= 2);
            let end = i + n;
            if stamp {
                push(out, i, end, Tok::Constant);
            } else if !line[end..].starts_with(|ch: char| ch.is_alphabetic() || ch == '_') {
                push(out, i, end, Tok::Number);
            }
            i = end.max(i + 1);
            continue;
        }
        if c.is_ascii_alphabetic() && !prev_word {
            let n = line[i..].bytes().take_while(u8::is_ascii_alphanumeric).count();
            let tok = match line[i..i + n].to_ascii_uppercase().as_str() {
                "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "CRIT" | "SEVERE" | "PANIC" | "EXCEPTION" | "FAILED" | "FAIL" => {
                    Some(Tok::Deleted)
                }
                "WARN" | "WARNING" => Some(Tok::Strong),
                "INFO" | "NOTICE" | "OK" | "SUCCESS" => Some(Tok::Inserted),
                "DEBUG" | "TRACE" | "VERBOSE" => Some(Tok::Comment),
                _ => None,
            };
            if let Some(tok) = tok {
                push(out, i, i + n, tok);
            }
            i += n;
            continue;
        }
        match c {
            b'"' => {
                let e = line[i + 1..].find('"').map_or(line.len(), |p| i + p + 2);
                push(out, i, e, Tok::String);
                i = e;
            }
            b'[' => {
                let e = line[i..].find(']').map_or(line.len(), |p| i + p + 1);
                push(out, i, e, Tok::Meta);
                i = e;
            }
            _ => i += char_len(&line[i..]),
        }
    }
}

fn csv(line: &str, out: &mut Vec<Span>) {
    let b = line.as_bytes();
    let mut i = 0;
    let mut start = 0;
    while i <= line.len() {
        if i == line.len() || (!matches!(b[i], b'"') && matches!(b[i], b',' | b';' | b'\t' | b'|')) {
            let field = line[start..i].trim();
            if !field.is_empty() && field.parse::<f64>().is_ok() {
                push(out, start, i, Tok::Number);
            }
            if i < line.len() {
                push(out, i, i + 1, Tok::Punct);
            }
            start = i + 1;
            i += 1;
            continue;
        }
        if b[i] == b'"' {
            let mut j = i + 1;
            while j < line.len() {
                if b[j] == b'"' {
                    if j + 1 < line.len() && b[j + 1] == b'"' {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            let e = (j + 1).min(line.len());
            push(out, i, e, Tok::String);
            i = e;
            continue;
        }
        i += char_len(&line[i..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lang: Lang, line: &str) -> Vec<(String, Tok)> {
        let mut out = Vec::new();
        lex(lang, line, &mut out);
        let mut last = 0;
        for s in &out {
            assert!(
                s.start >= last && s.end <= line.len() && line.is_char_boundary(s.start) && line.is_char_boundary(s.end),
                "{line:?} {s:?}"
            );
            last = s.end;
        }
        out.iter().map(|s| (line[s.start..s.end].to_string(), s.tok)).collect()
    }

    fn has(v: &[(String, Tok)], text: &str, tok: Tok) -> bool {
        v.iter().any(|(t, k)| t == text && *k == tok)
    }

    #[test]
    fn rst_marks() {
        assert!(has(&run(Lang::Rst, "======="), "=======", Tok::Heading));
        assert!(has(&run(Lang::Rst, ".. note:: careful"), ".. note::", Tok::Keyword));
        assert!(has(&run(Lang::Rst, ".. a comment"), ".. a comment", Tok::Comment));
        assert!(has(&run(Lang::Rst, ":param x: the x"), ":param x:", Tok::Key));
        let r = run(Lang::Rst, "- use ``code`` and **bold** and `a <http://x>`_");
        assert!(has(&r, "-", Tok::Keyword) && has(&r, "``code``", Tok::Code) && has(&r, "**bold**", Tok::Strong));
        assert!(has(&r, "`a <http://x>`_", Tok::Link));
    }

    #[test]
    fn asciidoc_marks() {
        assert!(has(&run(Lang::AsciiDoc, "== Title"), "== Title", Tok::Heading));
        assert!(has(&run(Lang::AsciiDoc, "// c"), "// c", Tok::Comment));
        assert!(has(&run(Lang::AsciiDoc, "----"), "----", Tok::Meta));
        assert!(has(&run(Lang::AsciiDoc, "[source,rust]"), "[source,rust]", Tok::Attr));
        assert!(has(&run(Lang::AsciiDoc, ":toc: left"), ":toc:", Tok::Key));
        let r = run(Lang::AsciiDoc, "* item with *bold* and `code`");
        assert!(has(&r, "*", Tok::Keyword) && has(&r, "*bold*", Tok::Strong) && has(&r, "`code`", Tok::Code));
        assert!(has(&run(Lang::AsciiDoc, "NOTE: x"), "NOTE:", Tok::Keyword));
    }

    #[test]
    fn tex_marks() {
        let r = run(Lang::Tex, "\\begin{document} $x^2$ \\% % c");
        assert!(has(&r, "\\begin", Tok::Keyword) && has(&r, "document", Tok::Type) && has(&r, "$x^2$", Tok::Code));
        assert!(has(&r, "% c", Tok::Comment));
        assert!(has(&run(Lang::Tex, "\\section{Intro}"), "\\section{Intro}", Tok::Heading));
    }

    #[test]
    fn subtitles_marks() {
        assert!(has(&run(Lang::Subtitles, "12"), "12", Tok::Number));
        let r = run(Lang::Subtitles, "00:00:01,000 --> 00:00:02,500");
        assert!(has(&r, "00:00:01,000", Tok::Constant) && has(&r, "-->", Tok::Punct) && has(&r, "00:00:02,500", Tok::Constant));
        assert!(has(&run(Lang::Subtitles, "<i>Hello</i>"), "<i>", Tok::Tag));
        assert!(has(&run(Lang::Subtitles, "WEBVTT"), "WEBVTT", Tok::Meta));
    }

    #[test]
    fn card_marks() {
        assert!(has(&run(Lang::Card, "BEGIN:VCALENDAR"), "BEGIN:VCALENDAR", Tok::Keyword));
        let r = run(Lang::Card, "DTSTART;TZID=Europe/Lisbon:20261212T100000");
        assert!(has(&r, "DTSTART", Tok::Key) && has(&r, "TZID", Tok::Attr) && has(&r, "Europe/Lisbon", Tok::Constant));
        assert!(has(&r, "20261212T100000", Tok::Number));
        assert!(has(&run(Lang::Card, " continued"), " continued", Tok::String));
    }

    #[test]
    fn rtf_log_csv() {
        let r = run(Lang::Rtf, "{\\rtf1\\ansi \\'e9 text}");
        assert!(has(&r, "\\rtf", Tok::Keyword) && has(&r, "1", Tok::Number) && has(&r, "\\'e9", Tok::Entity) && has(&r, "{", Tok::Meta));
        let r = run(Lang::Log, "2026-12-12 10:00:01 [main] ERROR failed \"x\" 42");
        assert!(has(&r, "2026-12-12", Tok::Constant) && has(&r, "ERROR", Tok::Deleted) && has(&r, "[main]", Tok::Meta));
        assert!(has(&r, "\"x\"", Tok::String) && has(&r, "42", Tok::Number));
        let r = run(Lang::Csv, "a,\"b,c\",3.5;x");
        assert!(has(&r, "\"b,c\"", Tok::String) && has(&r, "3.5", Tok::Number) && has(&r, ",", Tok::Punct));
    }

    #[test]
    fn never_panics_on_odd_lines() {
        for lang in [Lang::Rst, Lang::AsciiDoc, Lang::Tex, Lang::Subtitles, Lang::Card, Lang::Rtf, Lang::Log, Lang::Csv] {
            for l in [
                "",
                "é",
                "\\",
                "\\é",
                "``",
                "`",
                "\"",
                "[",
                "{\\",
                "--> ",
                ":",
                "::",
                "..",
                ". ",
                "$",
                "$$",
                "1",
                "é\"é,é",
                "<",
                "%é",
                "BEGIN:",
            ] {
                run(lang, l);
            }
        }
    }
}
