//! The documents that are not PDF, read from the bytes the host gives into what rview's engine lays out. A
//! preview shows the start of a large file: at most [`MAX_ROWS`] records of a CSV and [`MAX_LINES`] lines of
//! text. Nothing is read besides the bytes: no style sheets, no images (the host gives no folder for them).

use crate::Kind;
use rview_engine::csv::{self, CsvDoc};
use rview_engine::encoding;
use rview_engine::rich::{self, Block, Inline, RichDoc, Style};

/// Records of a CSV shown in a preview.
pub const MAX_ROWS: usize = 2000;
/// Lines of a text file shown in a preview.
pub const MAX_LINES: usize = 5000;

/// The document in `bytes`, of kind `kind` (not PDF).
pub fn rich(kind: Kind, bytes: &[u8]) -> RichDoc {
    match kind {
        Kind::Markdown => rich::markdown::parse(&encoding::decode(bytes, encoding::system_legacy()).text),
        Kind::Html => rich::html::parse(&rich::html::decode(bytes).0, None),
        Kind::Csv => csv::rich_doc_of(&CsvDoc::from_bytes(bytes), MAX_ROWS),
        Kind::Text | Kind::Pdf => text(&encoding::decode(bytes, encoding::system_legacy()).text),
    }
}

/// Text in a fixed-width font, a paragraph per line so long lines wrap; the spaces that start a line are kept.
fn text(s: &str) -> RichDoc {
    let style = Style { mono: true, size: 0.9, ..Style::default() };
    let blocks = s
        .lines()
        .take(MAX_LINES)
        .map(|line| {
            let line = line.replace('\t', "    ");
            let lead = line.len() - line.trim_start_matches(' ').len();
            let shown = format!("{}{}", "\u{a0}".repeat(lead), &line[lead..]);
            let shown = if shown.is_empty() { "\u{a0}".to_string() } else { shown };
            Block { margin_bottom: 0.0, ..Block::para(vec![Inline::Text(shown, style)]) }
        })
        .collect();
    RichDoc { blocks, ..RichDoc::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rview_engine::rich::Kind as B;

    #[test]
    fn each_kind_reads_into_blocks() {
        let md = rich(Kind::Markdown, b"# Title\n\nSome *text*.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(md.blocks.iter().any(|b| matches!(b.kind, B::Table(_))));
        let html = rich(Kind::Html, b"<html><body><h1>T</h1><p>p</p></body></html>");
        assert!(rich::plain_text(&html.blocks).contains('T'));
        let csv = rich(Kind::Csv, b"a,b\n1,2\n");
        let B::Table(t) = &csv.blocks[0].kind else { panic!() };
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn text_keeps_its_indent_and_stops_at_the_limit() {
        let doc = rich(Kind::Text, b"top\n\tinner\n\nend");
        assert_eq!(doc.blocks.len(), 4);
        let B::Para(v) = &doc.blocks[1].kind else { panic!() };
        let Inline::Text(t, s) = &v[0] else { panic!() };
        assert!(t.starts_with("\u{a0}\u{a0}\u{a0}\u{a0}inner") && s.mono, "{t:?}");
        let long = "x\n".repeat(MAX_LINES + 10);
        assert_eq!(rich(Kind::Text, long.as_bytes()).blocks.len(), MAX_LINES);
    }
}
