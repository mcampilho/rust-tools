//! Rich documents (Markdown and HTML) share one model: a tree of blocks
//! holding styled inline content. Parsers build it; `layout` turns it into
//! positioned drawing items for a given width and zoom.

pub mod css;
pub mod date;
pub mod extras;
pub mod html;
pub mod layout;
pub mod markdown;
pub mod math;
pub mod mermaid;

use crate::gfx::Color;
use std::path::PathBuf;

/// Inline text style. Sizes are relative to the document's base size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub size: f32,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub underline: bool,
    pub strike: bool,
    /// Index + 1 into `RichDoc::links` (0 = not a link).
    pub link: u32,
    /// -1 subscript, +1 superscript.
    pub valign: i8,
    /// Inline code: drawn on a subtle background.
    pub code: bool,
    /// Syntax token of highlighted code: `Tok` index + 1 (0 = none).
    pub tok: u8,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            bold: false,
            italic: false,
            mono: false,
            size: 1.0,
            color: None,
            bg: None,
            underline: false,
            strike: false,
            link: 0,
            valign: 0,
            code: false,
            tok: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String, Style),
    Break,
    Image {
        src: String,
        alt: String,
        width: Option<Length>,
        height: Option<Length>,
        style: Style,
    },
    /// Target of `#name` links.
    Anchor(String),
    /// A stacked fraction (maths): numerator over denominator.
    Frac(Vec<Inline>, Vec<Inline>),
    /// A radical sign with a bar over its contents (maths).
    Root(Vec<Inline>),
    /// An operator with limits above and below: top, the operator, bottom (maths).
    Limits(Vec<Inline>, Vec<Inline>, Vec<Inline>),
    /// A matrix, `cases` or aligned equations (maths).
    Matrix(MathMatrix),
}

/// Rows of cells, with the brackets drawn at the sides (`'\0'` for none).
#[derive(Clone, Debug, PartialEq)]
pub struct MathMatrix {
    pub rows: Vec<Vec<Vec<Inline>>>,
    pub open: char,
    pub close: char,
    pub align: MatAlign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatAlign {
    /// Matrices: cells centred in their columns.
    Center,
    /// `cases`: cells flush left.
    Left,
    /// `aligned`: columns alternately flush right and left, as around `=`.
    Aligned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Block {
    pub kind: Kind,
    pub align: Align,
    /// Vertical margins in em.
    pub margin_top: f32,
    pub margin_bottom: f32,
    /// Left indent in em.
    pub indent: f32,
    /// Inner padding in em (for blocks with a background).
    pub padding: f32,
    pub bg: Option<Color>,
    /// A bar on the left (block quotes).
    pub bar: bool,
    /// A rule below (Markdown h1/h2).
    pub underline: bool,
    pub anchor: Option<String>,
    /// Heading level (1 to 6), or 0 for other blocks.
    pub heading: u8,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Kind {
    #[default]
    Empty,
    Para(Vec<Inline>),
    /// Preformatted: line breaks and spaces kept, no wrapping.
    Pre(Vec<Inline>),
    List(List),
    Group(Vec<Block>),
    Rule,
    Table(Table),
    /// `<details>`: a summary line that opens and closes the body when clicked.
    Details(Details),
    /// A Mermaid flowchart.
    Diagram(mermaid::Diagram),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Details {
    /// Index + 1 into `RichDoc::links` of the `rview:details` link of the summary line; also the block's identity.
    pub link: u32,
    /// Open when the document is loaded (`<details open>`).
    pub open: bool,
    pub summary: Vec<Inline>,
    pub body: Vec<Block>,
}

/// Link target of the summary line of a `<details>`.
pub const DETAILS_HREF: &str = "rview:details";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct List {
    pub ordered: bool,
    pub start: u32,
    pub items: Vec<ListItem>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ListItem {
    pub blocks: Vec<Block>,
    /// Task list checkbox state.
    pub checked: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Table {
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
    pub blocks: Vec<Block>,
    pub header: bool,
    pub align: Align,
    pub colspan: usize,
    pub bg: Option<Color>,
}

#[derive(Clone, Debug, Default)]
pub struct RichDoc {
    pub blocks: Vec<Block>,
    pub links: Vec<String>,
    /// Folder for resolving relative links and images.
    pub base: PathBuf,
    pub title: Option<String>,
    pub page_bg: Option<Color>,
    pub page_color: Option<Color>,
    /// Maximum text column width in em (Markdown reads better narrower).
    pub max_width: Option<f32>,
    pub encoding: String,
    /// `<details>` blocks (by their link number) the user has toggled since the document was loaded.
    pub flipped: std::collections::HashSet<u32>,
}

impl Block {
    pub fn para(inlines: Vec<Inline>) -> Block {
        Block { kind: Kind::Para(inlines), margin_bottom: 0.8, ..Block::default() }
    }

    pub fn is_empty(&self) -> bool {
        match &self.kind {
            Kind::Empty => true,
            Kind::Para(v) => v.iter().all(|i| matches!(i, Inline::Text(t, _) if t.trim().is_empty())),
            Kind::Group(b) => b.iter().all(Block::is_empty) && self.bg.is_none(),
            Kind::Details(_) | Kind::Diagram(_) => false,
            _ => false,
        }
    }
}

/// Code as inline runs, syntax highlighted when the language is known.
pub fn code_inlines(lang: crate::syntax::Lang, code: String, base: Style) -> Vec<Inline> {
    if lang == crate::syntax::Lang::Plain || code.len() > 1 << 20 {
        return vec![Inline::Text(code, base)];
    }
    crate::syntax::highlight(lang, &code)
        .into_iter()
        .map(|(t, tok)| {
            let tok = if matches!(tok, crate::syntax::Tok::Text) { 0 } else { tok as u8 + 1 };
            Inline::Text(t, Style { tok, ..base })
        })
        .collect()
}

impl RichDoc {
    /// Whether the document has a picture for which `counts(src)` is true (`src` as written in the document).
    pub fn any_image(&self, counts: &dyn Fn(&str) -> bool) -> bool {
        fn inl(v: &[Inline], counts: &dyn Fn(&str) -> bool) -> bool {
            v.iter().any(|i| matches!(i, Inline::Image { src, .. } if counts(src)))
        }
        fn walk(blocks: &[Block], counts: &dyn Fn(&str) -> bool) -> bool {
            blocks.iter().any(|b| match &b.kind {
                Kind::Para(v) | Kind::Pre(v) => inl(v, counts),
                Kind::List(l) => l.items.iter().any(|i| walk(&i.blocks, counts)),
                Kind::Group(g) => walk(g, counts),
                Kind::Details(d) => inl(&d.summary, counts) || walk(&d.body, counts),
                Kind::Table(t) => t.rows.iter().any(|r| r.cells.iter().any(|c| walk(&c.blocks, counts))),
                Kind::Diagram(_) | Kind::Rule | Kind::Empty => false,
            })
        }
        walk(&self.blocks, counts)
    }
}

/// All text of a block tree (tests, accessibility).
pub fn plain_text(blocks: &[Block]) -> String {
    fn inl(v: &[Inline], out: &mut String) {
        for i in v {
            match i {
                Inline::Text(t, _) => out.push_str(t),
                Inline::Break => out.push('\n'),
                Inline::Image { alt, .. } => out.push_str(alt),
                Inline::Anchor(_) => {}
                Inline::Frac(n, d) => {
                    inl(n, out);
                    out.push('/');
                    inl(d, out);
                }
                Inline::Root(b) => inl(b, out),
                Inline::Matrix(m) => {
                    for (r, row) in m.rows.iter().enumerate() {
                        if r > 0 {
                            out.push('\n');
                        }
                        for (k, cell) in row.iter().enumerate() {
                            if k > 0 {
                                out.push(' ');
                            }
                            inl(cell, out);
                        }
                    }
                }
                Inline::Limits(t, b, u) => {
                    inl(b, out);
                    inl(u, out);
                    inl(t, out);
                }
            }
        }
    }
    fn walk(b: &[Block], out: &mut String) {
        for b in b {
            match &b.kind {
                Kind::Para(v) | Kind::Pre(v) => {
                    inl(v, out);
                    out.push('\n');
                }
                Kind::List(l) => l.items.iter().for_each(|i| walk(&i.blocks, out)),
                Kind::Group(g) => walk(g, out),
                Kind::Details(d) => {
                    inl(&d.summary, out);
                    out.push('\n');
                    walk(&d.body, out);
                }
                Kind::Diagram(d) => {
                    for n in &d.nodes {
                        out.push_str(&n.label);
                        out.push('\n');
                    }
                }
                Kind::Table(t) => {
                    for r in &t.rows {
                        for c in &r.cells {
                            walk(&c.blocks, out);
                        }
                    }
                }
                Kind::Rule | Kind::Empty => {}
            }
        }
    }
    let mut s = String::new();
    walk(blocks, &mut s);
    s
}
