//! JSON: laying it out over indented lines, or packing it in one. Numbers and strings stay as they were written, and so do
//! comments (`//` and `/* */`, as settings files have); anything else that is not JSON is refused with its place.

use crate::i18n::tr;

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    /// From 1.
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum T<'a> {
    Open(char),
    Close(char),
    Comma,
    Colon,
    Str(&'a str),
    /// A number, `true`, `false` or `null`.
    Word(&'a str),
    /// The text, and whether it goes to the end of its line.
    Comment(&'a str, bool),
}

fn error(text: &str, at: usize, msg: &str) -> Error {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let col = before[before.rfind('\n').map_or(0, |p| p + 1)..].chars().count() + 1;
    Error { line, col, msg: msg.to_string() }
}

/// Whether `s` is a number as JSON writes them.
fn is_number(s: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let s = s.strip_prefix('-').unwrap_or(s);
    let (mantissa, exp) = s.split_once(['e', 'E']).map_or((s, None), |(m, e)| (m, Some(e)));
    let (whole, frac) = mantissa.split_once('.').map_or((mantissa, None), |(w, f)| (w, Some(f)));
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && frac.is_none_or(digits)
        && exp.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
}

fn tokens(text: &str) -> Result<Vec<(T<'_>, usize)>, Error> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = if text.starts_with('\u{feff}') { 3 } else { 0 };
    while i < b.len() {
        let start = i;
        let t = match b[i] {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            c @ (b'{' | b'[') => T::Open(c as char),
            c @ (b'}' | b']') => T::Close(c as char),
            b',' => T::Comma,
            b':' => T::Colon,
            b'"' => {
                i += 1;
                loop {
                    match b.get(i) {
                        None | Some(b'\n') => return Err(error(text, start, &tr("The text in quotes is not closed"))),
                        Some(b'"') => break,
                        Some(b'\\') => i += 2,
                        Some(_) => i += 1,
                    }
                }
                T::Str(&text[start..=i])
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let end = text[i..].find('\n').map_or(b.len(), |p| i + p);
                i = end - 1;
                T::Comment(text[start..end].trim_end(), true)
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let Some(p) = text[i + 2..].find("*/") else { return Err(error(text, start, &tr("The comment is not closed"))) };
                i += p + 3;
                T::Comment(&text[start..=i], false)
            }
            _ => {
                let end = text[i..].find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '+' | '.')).map_or(b.len(), |p| i + p);
                let w = &text[i..end];
                if !matches!(w, "true" | "false" | "null") && !is_number(w) {
                    return Err(error(text, start, &tr("This is not JSON")));
                }
                i = end - 1;
                T::Word(w)
            }
        };
        out.push((t, start));
        i += 1;
    }
    Ok(out)
}

/// What may come next.
#[derive(Clone, Copy, PartialEq)]
enum Want {
    Value,
    /// A value, or the end of the list just opened.
    ValueOrEnd,
    Name,
    NameOrEnd,
    Colon,
    CommaOrEnd,
}

/// Lays the values of `text` out with `indent` per level, or packed (None). Several values in a row (JSON Lines) stay one
/// after the other, each starting its own line.
pub fn format(text: &str, indent: Option<&str>) -> Result<String, Error> {
    let toks = tokens(text)?;
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut open: Vec<char> = Vec::new();
    let mut want = Want::Value;
    // A line break is due before the next token (not before a comment that follows on the same line).
    let mut fresh = true;
    let line = |out: &mut String, depth: usize| {
        if !out.is_empty() {
            out.push('\n');
        }
        for _ in 0..depth {
            out.push_str(indent.unwrap_or(""));
        }
    };
    for (k, &(t, at)) in toks.iter().enumerate() {
        let bad = |msg: &str| Err(error(text, at, &tr(msg)));
        if let T::Comment(c, to_end) = t {
            // Packed, a comment to the end of the line would swallow what follows.
            let Some(_) = indent else {
                return bad("JSON with comments cannot be packed in one line");
            };
            let before = k.checked_sub(1).map_or(0, |p| toks[p].1);
            if k > 0 && !text[before..at].contains('\n') {
                out.push(' ');
            } else {
                line(&mut out, open.len());
            }
            out.push_str(c);
            fresh = fresh || to_end || text[at + c.len()..].trim_start_matches([' ', '\t', '\r']).starts_with('\n');
            continue;
        }
        let depth = open.len();
        let value = matches!(t, T::Open(_) | T::Str(_) | T::Word(_));
        match want {
            Want::Value | Want::ValueOrEnd if value => {}
            Want::ValueOrEnd | Want::NameOrEnd | Want::CommaOrEnd if matches!(t, T::Close(_)) && depth > 0 => {}
            Want::Name | Want::NameOrEnd if matches!(t, T::Str(_)) => {}
            Want::Colon if t == T::Colon => {}
            Want::CommaOrEnd if t == T::Comma && depth > 0 => {}
            Want::Value | Want::ValueOrEnd => return bad("A value was expected here"),
            Want::Name | Want::NameOrEnd => return bad("A name in double quotes was expected here"),
            Want::Colon => return bad("A colon was expected here"),
            Want::CommaOrEnd => return bad("A comma or the end was expected here"),
        }
        let done = if depth == 0 { Want::Value } else { Want::CommaOrEnd };
        let broken = indent.is_some() || depth == 0;
        match t {
            T::Close(c) => {
                let o = open.pop().unwrap_or('{');
                if (o == '{') != (c == '}') {
                    return bad("This closes something else");
                }
                let empty = matches!(want, Want::ValueOrEnd | Want::NameOrEnd) && matches!(toks[k - 1].0, T::Open(_));
                if indent.is_some() && !empty {
                    line(&mut out, open.len());
                }
                out.push(c);
                want = if open.is_empty() { Want::Value } else { Want::CommaOrEnd };
                fresh = open.is_empty();
                continue;
            }
            T::Comma => {
                out.push(',');
                want = if open.last() == Some(&'{') { Want::Name } else { Want::Value };
                fresh = true;
                continue;
            }
            T::Colon => {
                out.push_str(if indent.is_some() { ": " } else { ":" });
                want = Want::Value;
                fresh = false;
                continue;
            }
            _ => {}
        }
        if fresh && broken {
            line(&mut out, depth);
        }
        fresh = false;
        match t {
            T::Open(c) => {
                out.push(c);
                open.push(c);
                want = if c == '{' { Want::NameOrEnd } else { Want::ValueOrEnd };
                fresh = true;
            }
            T::Str(s) => {
                out.push_str(s);
                want = if matches!(want, Want::Name | Want::NameOrEnd) { Want::Colon } else { done };
                fresh = depth == 0;
            }
            T::Word(s) => {
                out.push_str(s);
                want = done;
                fresh = depth == 0;
            }
            _ => {}
        }
    }
    if !open.is_empty() || want == Want::Colon {
        return Err(error(text, text.trim_end().len(), &tr("Something opened here is not closed")));
    }
    if toks.iter().all(|t| matches!(t.0, T::Comment(..))) {
        return Err(error(text, 0, &tr("There is no JSON here")));
    }
    if text.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretty(s: &str) -> String {
        format(s, Some("  ")).unwrap()
    }

    #[test]
    fn laid_out_and_packed() {
        let src = r#"{"a":1.50,"b":[true,null,{"c":"x\"},y"}],"d":{},"e":[ ]}"#;
        let want = "{\n  \"a\": 1.50,\n  \"b\": [\n    true,\n    null,\n    {\n      \"c\": \"x\\\"},y\"\n    }\n  ],\n  \"d\": {},\n  \"e\": []\n}";
        assert_eq!(pretty(src), want);
        assert_eq!(pretty(want), want, "laying it out again changes nothing");
        assert_eq!(format(want, None).unwrap(), r#"{"a":1.50,"b":[true,null,{"c":"x\"},y"}],"d":{},"e":[]}"#);
        assert_eq!(pretty("7\n"), "7\n");
        assert_eq!(format("{\"a\": 1}\n{\"a\": 2}\n", None).unwrap(), "{\"a\":1}\n{\"a\":2}\n", "JSON Lines");
        assert_eq!(format("[1, 2] [3]", None).unwrap(), "[1,2]\n[3]");
    }

    #[test]
    fn comments_stay() {
        let src = "// top\n{\n// one\n\"a\": 1, // after\n/* two */ \"b\": [2 /* in */]\n}";
        let out = pretty(src);
        assert_eq!(out, "// top\n{\n  // one\n  \"a\": 1, // after\n  /* two */\n  \"b\": [\n    2 /* in */\n  ]\n}");
        assert_eq!(pretty(&out), out);
        assert!(format(src, None).is_err());
    }

    #[test]
    fn mistakes_are_placed() {
        for (src, line, col) in [
            ("{\"a\" 1}", 1, 6),
            ("{\n  \"a\": 1,\n}", 3, 1),
            ("[1 2]", 1, 4),
            ("[1, 2", 1, 6),
            ("{\"a\": [1}", 1, 9),
            ("{a: 1}", 1, 2),
            ("[01]", 1, 2),
            ("[\"x]", 1, 2),
            ("{\"é\": tru}", 1, 7),
            ("]", 1, 1),
            ("{\"a\"", 1, 5),
            ("", 1, 1),
        ] {
            let e = format(src, Some("  ")).expect_err(src);
            assert_eq!((e.line, e.col), (line, col), "{src}: {}", e.msg);
        }
        // Deep nesting is no trouble.
        let deep = "[".repeat(50_000) + &"]".repeat(50_000);
        assert!(format(&deep, None).is_ok());
    }
}
