//! Markdown → rich document, via pulldown-cmark (CommonMark + GitHub
//! tables, task lists, strikethrough and footnotes). HTML embedded in
//! Markdown is handed to the HTML parser.

use super::{html, Align, Block, Inline, Kind, List, ListItem, RichDoc, Row, Style, Table};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;

pub const HEADING_SIZES: [f32; 6] = [2.0, 1.5, 1.25, 1.0, 0.875, 0.85];

enum Frame {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    Footnote(String, Vec<Block>),
    List(List),
    Table {
        table: Table,
        aligns: Vec<Alignment>,
        head: bool,
    },
    /// Between `<details>` and `</details>` (they arrive as separate HTML blocks around Markdown).
    Details {
        link: u32,
        open: bool,
        summary: Vec<Inline>,
        blocks: Vec<Block>,
    },
}

struct Builder {
    stack: Vec<Frame>,
    inlines: Vec<Inline>,
    styles: Vec<Style>,
    links: Vec<String>,
    heading: Option<(usize, Option<String>)>,
    code: Option<String>,
    code_lang: crate::syntax::Lang,
    /// The code block being read is fenced as `mermaid`.
    mermaid: bool,
    image: Option<(String, String)>,
    html: String,
    html_tags: Vec<String>,
    slugs: HashMap<String, usize>,
    /// `*[HTML]: …` definitions: the abbreviations underlined in the text.
    abbrs: Vec<(String, String)>,
    /// Text of the current run, not yet added to `inlines` (see `flush_text`).
    pending: String,
}

/// Look of a `::: kind` container: title colour and background.
fn container_look(kind: &str) -> (&'static str, u32, u32) {
    match kind.split_whitespace().next().unwrap_or("").to_ascii_lowercase().as_str() {
        "warning" | "caution" | "attention" => ("⚠ ", 0xD9480F, 0xFFF4EC),
        "danger" | "error" | "failure" | "bug" => ("⛔ ", 0xC92A2A, 0xFFF0F0),
        "tip" | "hint" | "success" | "check" => ("✔ ", 0x2B8A3E, 0xEEF9F0),
        "info" | "note" | "abstract" | "important" => ("ℹ ", 0x1C7ED6, 0xEDF5FF),
        _ => ("", 0x495057, 0xF1F3F5),
    }
}

/// GitHub-style heading anchor: lowercase, punctuation dropped, spaces to `-`.
pub fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c.to_lowercase().next().unwrap_or(c))
            } else if c == ' ' {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

impl Builder {
    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn push_style(&mut self, f: impl FnOnce(&mut Style)) {
        let mut s = self.style();
        f(&mut s);
        self.styles.push(s);
    }

    fn pop_style(&mut self) {
        if self.styles.len() > 1 {
            self.styles.pop();
        }
    }

    /// The block most recently added to the frame being built.
    fn last_block_mut(&mut self) -> Option<&mut Block> {
        match self.stack.last_mut() {
            Some(Frame::Root(v) | Frame::Quote(v) | Frame::Footnote(_, v) | Frame::Details { blocks: v, .. }) => v.last_mut(),
            Some(Frame::List(l)) => l.items.last_mut().and_then(|i| i.blocks.last_mut()),
            _ => None,
        }
    }

    fn push_block(&mut self, b: Block) {
        match self.stack.last_mut() {
            Some(Frame::Root(v) | Frame::Quote(v) | Frame::Footnote(_, v) | Frame::Details { blocks: v, .. }) => v.push(b),
            Some(Frame::List(l)) => {
                if l.items.is_empty() {
                    l.items.push(ListItem::default());
                }
                l.items.last_mut().expect("item").blocks.push(b);
            }
            Some(Frame::Table { .. }) | None => {}
        }
    }

    /// Ends the current run of inline content as a paragraph.
    fn flush(&mut self) {
        self.flush_html();
        if self.inlines.is_empty() {
            return;
        }
        let inlines = std::mem::take(&mut self.inlines);
        if inlines.iter().all(|i| matches!(i, Inline::Text(t, _) if t.trim().is_empty())) {
            return;
        }
        self.push_block(Block::para(inlines));
    }

    fn flush_html(&mut self) {
        if self.html.is_empty() {
            return;
        }
        let src = std::mem::take(&mut self.html);
        // `<details>` opens and closes across Markdown blocks: cut the HTML at its tags.
        let lower = src.to_ascii_lowercase();
        let mut at = 0;
        while let Some(rel) = lower[at..].find("<details").or_else(|| lower[at..].find("</details")) {
            let tag = at + rel;
            self.html_blocks(&src[at..tag]);
            let end = lower[tag..].find('>').map_or(src.len(), |e| tag + e + 1);
            if lower[tag..].starts_with("</") {
                self.close_details();
                at = end;
            } else {
                let open = lower[tag..end].split_whitespace().skip(1).any(|a| a.trim_end_matches('>') == "open");
                // The summary comes first, if there is one.
                let rest = &lower[end..];
                let (summary, next) = match rest.trim_start().strip_prefix("<summary") {
                    Some(s) => {
                        let s0 = end + (rest.len() - rest.trim_start().len()) + "<summary".len();
                        let open_end = lower[s0..].find('>').map_or(src.len(), |e| s0 + e + 1);
                        let close = lower[open_end..].find("</summary>").map_or(src.len(), |e| open_end + e);
                        let _ = s;
                        (src[open_end..close].to_string(), (close + "</summary>".len()).min(src.len()))
                    }
                    None => (String::new(), end),
                };
                let mut inl = Vec::new();
                for b in html::fragment(&summary, &mut self.links) {
                    if let Kind::Para(v) | Kind::Pre(v) = b.kind {
                        inl.extend(v);
                    }
                }
                if inl.is_empty() {
                    inl.push(Inline::Text("Details".to_string(), Style::default()));
                }
                self.links.push(String::new());
                let link = self.links.len() as u32;
                self.links[link as usize - 1] = format!("{}:{link}", super::DETAILS_HREF);
                self.stack.push(Frame::Details { link, open, summary: inl, blocks: Vec::new() });
                at = next;
            }
        }
        self.html_blocks(&src[at..]);
    }

    fn html_blocks(&mut self, src: &str) {
        if src.trim().is_empty() {
            return;
        }
        for b in html::fragment(src, &mut self.links) {
            self.push_block(b);
        }
    }

    /// `</details>`: the blocks since `<details>` become one block (a stray one is ignored).
    fn close_details(&mut self) {
        self.flush();
        if matches!(self.stack.last(), Some(Frame::Details { .. })) {
            let Some(Frame::Details { link, open, summary, blocks }) = self.stack.pop() else { return };
            let details = super::Details { link, open, summary, body: blocks };
            self.push_block(Block { kind: Kind::Details(details), margin_top: 0.4, margin_bottom: 0.8, ..Block::default() });
        }
    }

    fn text(&mut self, t: &str) {
        if let Some(code) = &mut self.code {
            code.push_str(t);
        } else if let Some((_, alt)) = &mut self.image {
            alt.push_str(t);
        } else {
            // Kept until something else comes: the parser cuts the text at `^`, `~`..., and the extras
            // (19^th^) need the whole run.
            self.pending.push_str(t);
        }
    }

    /// Adds the text waiting in `pending` to the inlines, with emoji, ^sup^, ~sub~, ++ins++, ==mark== and
    /// abbreviations. Links keep their text as written.
    fn flush_text(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let t = std::mem::take(&mut self.pending);
        let s = self.style();
        if s.link == 0 {
            self.inlines.extend(super::extras::decorate(&t, s, &self.abbrs));
        } else {
            self.inlines.push(Inline::Text(t, s));
        }
    }

    fn inline_html(&mut self, raw: &str) {
        let t = raw.trim();
        let Some(inner) = t.strip_prefix('<').and_then(|t| t.strip_suffix('>')) else {
            return self.text(raw);
        };
        let closing = inner.starts_with('/');
        let inner = inner.trim_start_matches('/').trim_end_matches('/');
        let name: String = inner.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if closing {
            if let Some(pos) = self.html_tags.iter().rposition(|t| *t == name) {
                self.html_tags.truncate(pos);
                if name != "br" && self.styles.len() > 1 {
                    self.pop_style();
                }
            }
            return;
        }
        match name.as_str() {
            "br" => self.inlines.push(Inline::Break),
            "img" => {
                let attrs = html::parse_attrs(&inner[3..]);
                let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                let src = get("src").unwrap_or_default();
                let style = self.style();
                self.inlines.push(Inline::Image {
                    src,
                    alt: get("alt").unwrap_or_default(),
                    width: get("width").and_then(|v| html::length(&v)),
                    height: get("height").and_then(|v| html::length(&v)),
                    style,
                });
            }
            "b" | "strong" | "i" | "em" | "u" | "ins" | "s" | "del" | "strike" | "code" | "kbd" | "sub" | "sup" | "mark" | "small"
            | "a" => {
                let link = if name == "a" {
                    let attrs = html::parse_attrs(&inner[1..]);
                    attrs.iter().find(|(n, _)| n == "href").map(|(_, v)| {
                        self.links.push(v.clone());
                        self.links.len() as u32
                    })
                } else {
                    None
                };
                self.push_style(|s| match name.as_str() {
                    "b" | "strong" => s.bold = true,
                    "i" | "em" => s.italic = true,
                    "u" | "ins" => s.underline = true,
                    "s" | "del" | "strike" => s.strike = true,
                    "code" | "kbd" => {
                        s.mono = true;
                        s.code = true;
                    }
                    "sub" => {
                        s.valign = -1;
                        s.size *= 0.8;
                    }
                    "sup" => {
                        s.valign = 1;
                        s.size *= 0.8;
                    }
                    "mark" => s.bg = Some(crate::gfx::Color::rgb(0xFFF3A3)),
                    "small" => s.size *= 0.85,
                    _ => {
                        if let Some(l) = link {
                            s.link = l;
                        }
                    }
                });
                self.html_tags.push(name);
            }
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => self.flush(),
            Tag::Heading { level, id, .. } => {
                self.flush();
                let n = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                self.heading = Some((n, id.map(|s| s.to_string())));
                self.push_style(|s| {
                    s.bold = true;
                    s.size = HEADING_SIZES[n - 1];
                });
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.stack.push(Frame::Quote(Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                self.mermaid = matches!(&kind, CodeBlockKind::Fenced(info) if info.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("mermaid")));
                self.code_lang = match kind {
                    CodeBlockKind::Fenced(info) => crate::syntax::from_tag(&info),
                    CodeBlockKind::Indented => crate::syntax::Lang::Plain,
                };
                self.code = Some(String::new());
            }
            Tag::List(start) => {
                self.flush();
                self.stack.push(Frame::List(List { ordered: start.is_some(), start: start.unwrap_or(1) as u32, items: Vec::new() }));
            }
            Tag::Item => {
                self.flush();
                if let Some(Frame::List(l)) = self.stack.last_mut() {
                    l.items.push(ListItem::default());
                }
            }
            Tag::FootnoteDefinition(label) => {
                self.flush();
                self.stack.push(Frame::Footnote(label.to_string(), Vec::new()));
            }
            Tag::Table(aligns) => {
                self.flush();
                self.stack.push(Frame::Table { table: Table::default(), aligns, head: false });
            }
            Tag::TableHead => {
                if let Some(Frame::Table { table, head, .. }) = self.stack.last_mut() {
                    *head = true;
                    table.rows.push(Row::default());
                }
            }
            Tag::TableRow => {
                if let Some(Frame::Table { table, head, .. }) = self.stack.last_mut() {
                    *head = false;
                    table.rows.push(Row::default());
                }
            }
            Tag::TableCell => self.inlines.clear(),
            Tag::Emphasis => self.push_style(|s| s.italic = true),
            Tag::Strong => self.push_style(|s| s.bold = true),
            Tag::Strikethrough => self.push_style(|s| s.strike = true),
            Tag::Superscript => self.push_style(|s| {
                s.valign = 1;
                s.size *= 0.8;
            }),
            Tag::Subscript => self.push_style(|s| {
                s.valign = -1;
                s.size *= 0.8;
            }),
            Tag::DefinitionList => self.flush(),
            Tag::DefinitionListTitle => self.flush(),
            Tag::DefinitionListDefinition => {
                self.flush();
                self.stack.push(Frame::Quote(Vec::new()));
            }
            Tag::Link { dest_url, .. } => {
                self.links.push(dest_url.to_string());
                let n = self.links.len() as u32;
                self.push_style(|s| s.link = n);
            }
            Tag::Image { dest_url, .. } => self.image = Some((dest_url.to_string(), String::new())),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                self.flush_html();
                self.pop_style();
                let inlines = std::mem::take(&mut self.inlines);
                let Some((n, id)) = self.heading.take() else { return };
                let text = super::plain_text(&[Block::para(inlines.clone())]);
                let mut anchor = id.unwrap_or_else(|| slug(&text));
                let count = self.slugs.entry(anchor.clone()).or_insert(0);
                if *count > 0 {
                    anchor = format!("{anchor}-{count}");
                }
                *count += 1;
                self.push_block(Block {
                    kind: Kind::Para(inlines),
                    margin_top: if n <= 2 { 1.2 } else { 1.0 },
                    margin_bottom: if n <= 2 { 0.6 } else { 0.5 },
                    underline: n <= 2,
                    anchor: Some(anchor),
                    heading: n as u8,
                    ..Block::default()
                });
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                if let Some(Frame::Quote(blocks)) = self.stack.pop() {
                    self.push_block(Block { kind: Kind::Group(blocks), indent: 1.0, bar: true, margin_bottom: 0.8, ..Block::default() });
                }
            }
            TagEnd::CodeBlock => {
                let mut code = self.code.take().unwrap_or_default();
                if code.ends_with('\n') {
                    code.pop();
                }
                // A Mermaid flowchart is drawn; any other Mermaid diagram stays as code.
                if std::mem::take(&mut self.mermaid) {
                    if let Some(d) = super::mermaid::parse(&code) {
                        self.push_block(Block { kind: Kind::Diagram(d), margin_bottom: 0.8, ..Block::default() });
                        return;
                    }
                }
                let style = Style { mono: true, size: 0.9, ..Style::default() };
                let inlines = super::code_inlines(self.code_lang, code, style);
                self.push_block(Block { kind: Kind::Pre(inlines), margin_bottom: 0.8, padding: 0.8, ..Block::default() });
            }
            TagEnd::List(_) => {
                self.flush();
                if let Some(Frame::List(l)) = self.stack.pop() {
                    self.push_block(Block { kind: Kind::List(l), margin_bottom: 0.8, ..Block::default() });
                }
            }
            TagEnd::Item => self.flush(),
            TagEnd::FootnoteDefinition => {
                self.flush();
                if let Some(Frame::Footnote(label, mut blocks)) = self.stack.pop() {
                    let mark = Inline::Text(format!("{label}. "), Style { bold: true, size: 0.85, ..Style::default() });
                    match blocks.first_mut().map(|b| &mut b.kind) {
                        Some(Kind::Para(v)) => v.insert(0, mark),
                        _ => blocks.insert(0, Block::para(vec![mark])),
                    }
                    self.push_block(Block {
                        kind: Kind::Group(blocks),
                        anchor: Some(format!("fn-{label}")),
                        margin_bottom: 0.4,
                        ..Block::default()
                    });
                }
            }
            TagEnd::TableCell => {
                self.flush_html();
                let inlines = std::mem::take(&mut self.inlines);
                if let Some(Frame::Table { table, aligns, head }) = self.stack.last_mut() {
                    if let Some(row) = table.rows.last_mut() {
                        let align = match aligns.get(row.cells.len()) {
                            Some(Alignment::Center) => Align::Center,
                            Some(Alignment::Right) => Align::Right,
                            _ => Align::Left,
                        };
                        let inlines = if *head {
                            inlines
                                .into_iter()
                                .map(|i| match i {
                                    Inline::Text(t, s) => Inline::Text(t, Style { bold: true, ..s }),
                                    other => other,
                                })
                                .collect()
                        } else {
                            inlines
                        };
                        row.cells.push(super::Cell {
                            blocks: vec![Block { kind: Kind::Para(inlines), ..Block::default() }],
                            header: *head,
                            align,
                            colspan: 1,
                            bg: None,
                        });
                    }
                }
            }
            TagEnd::Table => {
                if let Some(Frame::Table { table, .. }) = self.stack.pop() {
                    self.push_block(Block { kind: Kind::Table(table), margin_bottom: 0.8, ..Block::default() });
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Superscript | TagEnd::Subscript => {
                self.pop_style()
            }
            TagEnd::DefinitionList => self.flush(),
            TagEnd::DefinitionListTitle => {
                // The term: a paragraph of its own, kept close to its definition.
                let had = !self.inlines.is_empty();
                self.flush();
                if had {
                    if let Some(b) = self.last_block_mut() {
                        b.margin_bottom = 0.3;
                    }
                }
            }
            TagEnd::DefinitionListDefinition => {
                self.flush();
                if let Some(Frame::Quote(blocks)) = self.stack.pop() {
                    self.push_block(Block { kind: Kind::Group(blocks), indent: 1.5, margin_bottom: 0.6, ..Block::default() });
                }
            }
            TagEnd::Image => {
                if let Some((src, alt)) = self.image.take() {
                    let style = self.style();
                    self.inlines.push(Inline::Image { src, alt, width: None, height: None, style });
                }
            }
            _ => {}
        }
    }
}

impl Builder {
    /// Reads one stretch of Markdown source into the frame being built.
    fn run(&mut self, src: &str) {
        let opts = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_HEADING_ATTRIBUTES
            | Options::ENABLE_SUPERSCRIPT
            | Options::ENABLE_SUBSCRIPT
            | Options::ENABLE_DEFINITION_LIST
            | Options::ENABLE_MATH;
        for ev in Parser::new_ext(src, opts) {
            self.event(ev);
        }
        self.flush_text();
        self.flush();
    }

    /// A `::: kind` container: its inside read as Markdown, in a box with a title.
    fn container(&mut self, kind: &str, body: &str) {
        self.flush();
        let (icon, fg, bg) = container_look(kind);
        let name = kind.trim();
        let title = if name.is_empty() { String::new() } else { format!("{icon}{}", name.to_uppercase()) };
        self.stack.push(Frame::Quote(Vec::new()));
        self.run(body);
        let Some(Frame::Quote(mut blocks)) = self.stack.pop() else { return };
        if !title.is_empty() {
            let style = Style { bold: true, size: 0.9, color: Some(crate::gfx::Color::rgb(fg)), ..Style::default() };
            blocks.insert(0, Block { margin_bottom: 0.4, ..Block::para(vec![Inline::Text(title, style)]) });
        }
        self.push_block(Block {
            kind: Kind::Group(blocks),
            bg: Some(crate::gfx::Color::rgb(bg)),
            bar: true,
            padding: 0.8,
            margin_bottom: 0.8,
            ..Block::default()
        });
    }

    fn event(&mut self, ev: Event) {
        let b = self;
        if !matches!(ev, Event::Text(_) | Event::SoftBreak) {
            b.flush_text();
        }
        if !matches!(ev, Event::Html(_)) {
            b.flush_html();
        }
        match ev {
            Event::Start(t) => b.start(t),
            Event::End(t) => b.end(t),
            Event::Text(t) => b.text(&t),
            Event::Code(t) => {
                let s = Style { mono: true, code: true, ..b.style() };
                b.inlines.push(Inline::Text(t.to_string(), s));
            }
            Event::InlineMath(t) => {
                let v = super::math::render(&t, b.style());
                b.inlines.extend(v);
            }
            Event::DisplayMath(t) => {
                // Alone on its lines, centred.
                b.flush();
                let v = super::math::render_display(&t, Style { size: b.style().size * 1.1, ..b.style() });
                b.push_block(Block { align: Align::Center, ..Block::para(v) });
            }
            Event::Html(t) => b.html.push_str(&t),
            Event::InlineHtml(t) => b.inline_html(&t),
            Event::SoftBreak => b.text(" "),
            Event::HardBreak => b.inlines.push(Inline::Break),
            Event::Rule => {
                b.flush();
                b.push_block(Block { kind: Kind::Rule, margin_top: 0.6, margin_bottom: 1.0, ..Block::default() });
            }
            Event::TaskListMarker(done) => {
                if let Some(Frame::List(l)) = b.stack.last_mut() {
                    if let Some(item) = l.items.last_mut() {
                        item.checked = Some(done);
                    }
                }
            }
            Event::FootnoteReference(label) => {
                b.links.push(format!("#fn-{label}"));
                let n = b.links.len() as u32;
                let s = Style { valign: 1, size: b.style().size * 0.8, link: n, ..b.style() };
                b.inlines.push(Inline::Text(format!("[{label}]"), s));
            }
        }
    }
}

/// Parses Markdown into a rich document.
pub fn parse(src: &str) -> RichDoc {
    let src = super::date::apply(src);
    let (src, abbrs) = super::extras::take_abbreviations(&super::math::convert_delimiters(&src));
    let mut b = Builder {
        stack: vec![Frame::Root(Vec::new())],
        inlines: Vec::new(),
        styles: vec![Style::default()],
        links: Vec::new(),
        heading: None,
        code: None,
        code_lang: crate::syntax::Lang::Plain,
        mermaid: false,
        image: None,
        html: String::new(),
        html_tags: Vec::new(),
        slugs: HashMap::new(),
        abbrs,
        pending: String::new(),
    };
    for part in super::extras::split_containers(&src) {
        match part {
            super::extras::Part::Text(t) => b.run(&t),
            super::extras::Part::Container(kind, body) => b.container(&kind, &body),
        }
    }
    b.flush();
    // Close anything left open (pulldown-cmark always balances events, but
    // stay safe).
    while b.stack.len() > 1 {
        let kind = match b.stack.pop() {
            Some(Frame::Quote(v) | Frame::Footnote(_, v) | Frame::Root(v) | Frame::Details { blocks: v, .. }) => Kind::Group(v),
            Some(Frame::List(l)) => Kind::List(l),
            Some(Frame::Table { table, .. }) => Kind::Table(table),
            None => Kind::Empty,
        };
        b.push_block(Block { kind, ..Block::default() });
    }
    let blocks = match b.stack.pop() {
        Some(Frame::Root(v)) => v,
        _ => Vec::new(),
    };
    let title = blocks.iter().find_map(|bl| match (&bl.kind, bl.underline) {
        (Kind::Para(v), true) => Some(super::plain_text(&[Block::para(v.clone())]).trim().to_string()),
        _ => None,
    });
    RichDoc { blocks, links: b.links, title, max_width: Some(52.0), ..RichDoc::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(d: &RichDoc) -> Vec<&'static str> {
        d.blocks
            .iter()
            .map(|b| match b.kind {
                Kind::Para(_) => "p",
                Kind::Pre(_) => "pre",
                Kind::List(_) => "list",
                Kind::Group(_) => "group",
                Kind::Rule => "hr",
                Kind::Table(_) => "table",
                Kind::Details(_) => "details",
                Kind::Diagram(_) => "diagram",
                Kind::Empty => "empty",
            })
            .collect()
    }

    #[test]
    fn structure() {
        let d = parse("# Title\n\nSome *em* and **strong** `code`.\n\n- a\n- [x] b\n\n> quote\n\n```\nfn x() {}\n```\n\n---\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n");
        assert_eq!(kinds(&d), ["p", "p", "list", "group", "pre", "hr", "table"]);
        assert_eq!(d.title.as_deref(), Some("Title"));
        assert_eq!(d.blocks[0].anchor.as_deref(), Some("title"));
        let Kind::List(l) = &d.blocks[2].kind else { panic!() };
        assert_eq!(l.items.len(), 2);
        assert_eq!(l.items[1].checked, Some(true));
        let Kind::Table(t) = &d.blocks[6].kind else { panic!() };
        assert_eq!(t.rows.len(), 2);
        assert!(t.rows[0].cells[0].header);
        assert_eq!(t.rows[1].cells[1].align, Align::Right);
        let text = super::super::plain_text(&d.blocks);
        assert!(text.contains("Some em and strong code."), "{text}");
    }

    #[test]
    fn links_images_and_html() {
        let d = parse("See [docs](other.md#x) ![logo](img/a.png)\n\n<p align=\"center\"><b>Hi</b><br>there</p>\n\nA<br>B");
        assert_eq!(d.links, vec!["other.md#x".to_string()]);
        let Kind::Para(v) = &d.blocks[0].kind else { panic!() };
        assert!(v.iter().any(|i| matches!(i, Inline::Image { src, alt, .. } if src == "img/a.png" && alt == "logo")));
        assert_eq!(d.blocks[1].align, Align::Center);
        let Kind::Para(v) = &d.blocks[2].kind else { panic!() };
        assert!(v.contains(&Inline::Break));
    }

    #[test]
    fn finds_pictures_anywhere_in_the_tree() {
        let any = |src: &str| parse(src).any_image(&|_| true);
        assert!(!any("# Only text\n\n- a\n- b\n\n| A |\n|---|\n| 1 |\n\n```mermaid\ngraph TD\nA --> B\n```\n"));
        assert!(any("![x](a.png)"));
        assert!(any("- item\n- ![x](a.png)"));
        assert!(any("> quote ![x](a.png)"));
        assert!(any("| A |\n|---|\n| ![x](a.png) |"));
        assert!(any("<details><summary>s</summary>\n\n![x](a.png)\n\n</details>"));
        assert!(any("<p><img src=\"a.png\"></p>"));
        // The caller can leave some out (pictures that will not be fetched).
        assert!(!parse("![x](https://e.org/a.png)").any_image(&|s| !s.contains("://")));
    }

    #[test]
    fn code_blocks_are_highlighted() {
        let d = parse(
            "```rust
fn main() {} // x
```

```
plain
```
",
        );
        let Kind::Pre(v) = &d.blocks[0].kind else { panic!() };
        let toks: Vec<u8> = v.iter().filter_map(|i| if let Inline::Text(_, s) = i { Some(s.tok) } else { None }).collect();
        assert!(toks.contains(&(crate::syntax::Tok::Keyword as u8 + 1)), "{v:?}");
        assert!(toks.contains(&(crate::syntax::Tok::Comment as u8 + 1)));
        let Kind::Pre(v) = &d.blocks[1].kind else { panic!() };
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn extras_of_markdown_it() {
        let d = parse("H~2~O and 19^th^ :wink: ++new++ ==hi==\n\n*[HTML]: Hyper Text Markup Language\n\nUse HTML.");
        let Kind::Para(v) = &d.blocks[0].kind else { panic!() };
        let sub = v.iter().find_map(|i| match i {
            Inline::Text(t, s) if t == "2" => Some(s.valign),
            _ => None,
        });
        assert_eq!(sub, Some(-1));
        assert!(v.iter().any(|i| matches!(i, Inline::Text(t, s) if t == "th" && s.valign == 1)));
        assert!(v.iter().any(|i| matches!(i, Inline::Text(t, _) if t == "😉")));
        assert!(v.iter().any(|i| matches!(i, Inline::Text(t, s) if t == "new" && s.underline)));
        assert!(v.iter().any(|i| matches!(i, Inline::Text(t, s) if t == "hi" && s.bg.is_some())));
        assert_eq!(d.blocks.len(), 2, "the abbreviation line is not shown");
        let Kind::Para(v) = &d.blocks[1].kind else { panic!() };
        assert!(v.iter().any(|i| matches!(i, Inline::Text(t, s) if t == "HTML" && s.underline)));
    }

    #[test]
    fn mermaid_flowcharts_are_diagrams_and_other_kinds_stay_code() {
        let d = parse("```mermaid\ngraph TD\nA --> B\n```\n\n```mermaid\nsequenceDiagram\nA->>B: hi\n```\n");
        assert_eq!(kinds(&d), ["diagram", "pre"]);
        let Kind::Diagram(g) = &d.blocks[0].kind else { panic!() };
        assert_eq!((g.nodes.len(), g.edges.len()), (2, 1));
    }

    #[test]
    fn details_hold_the_markdown_up_to_their_end() {
        let src = "before\n\n<details>\n<summary>Click <b>me</b></summary>\n\nHidden text.\n\n- one\n- two\n\n```js\nlet x;\n```\n</details>\n\nafter\n\n<details open><summary>Shown</summary>inline body</details>\n";
        let d = parse(src);
        assert_eq!(kinds(&d), ["p", "details", "p", "details"], "{d:?}");
        let Kind::Details(a) = &d.blocks[1].kind else { panic!() };
        assert!(!a.open && super::super::plain_text(&a.body).contains("let x;") && a.body.len() == 3, "{a:?}");
        assert!(super::super::plain_text(&[Block::para(a.summary.clone())]).contains("Click me"));
        assert_eq!(d.links[a.link as usize - 1], format!("rview:details:{}", a.link));
        let Kind::Details(b) = &d.blocks[3].kind else { panic!() };
        assert!(b.open && super::super::plain_text(&b.body).contains("inline body"));
        assert_ne!(a.link, b.link);
    }

    #[test]
    fn maths_inline_and_display() {
        let d = parse("Euler: $e^{i\\pi} + 1 = 0$, costs $5 and $6.\n\n$$\\int_0^1 x\\,dx = \\frac{1}{2}$$\n\nafter");
        let text = super::super::plain_text(&d.blocks);
        assert!(text.contains('π') && text.contains('∫') && text.contains("1/2"), "{text}");
        assert!(!text.contains("\\pi") && !text.contains("$$"), "{text}");
        let centred = d.blocks.iter().filter(|b| b.align == Align::Center).count();
        assert_eq!(centred, 1);
    }

    #[test]
    fn definition_lists_and_containers() {
        let d = parse("Term 1\n: Definition 1\n\nTerm 2\n: Definition 2\n\n::: warning\nhere be dragons\n:::\n\nafter");
        let text = super::super::plain_text(&d.blocks);
        for want in ["Term 1", "Definition 1", "Term 2", "Definition 2", "WARNING", "here be dragons", "after"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(!text.contains(": Definition") && !text.contains(":::"), "{text}");
        let boxed = d.blocks.iter().find(|b| b.bg.is_some() && b.bar).expect("container");
        assert!(matches!(&boxed.kind, Kind::Group(g) if g.len() == 2));
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Hello, World!"), "hello-world");
        assert_eq!(slug("Ünïcode Title 2"), "ünïcode-title-2");
        let d = parse("# A\n# A\n");
        assert_eq!(d.blocks[1].anchor.as_deref(), Some("a-1"));
    }
}
