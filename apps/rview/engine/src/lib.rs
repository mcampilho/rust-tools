//! rview's documents without a window: Markdown and HTML read into a [`rich::RichDoc`], CSV and text decoded,
//! laid out for a width ([`rich::layout`]) and drawn with `rt-gfx`. rview's window uses it, and so does its
//! preview handler (`apps/rview/preview`), so the preview pane of Explorer and Outlook shows a document as rview
//! does. Nothing here opens a window, touches the network or runs anything.

pub mod csv;
pub mod encoding;
pub mod gfx;
pub mod rich;
pub mod syntax;

use gfx::Color;
use rich::Align;

/// The block structure around the text of a layout (and of what is copied from it): paragraphs, quotes, lists,
/// tables.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    /// `heading` is 1 to 6, or 0 for body text.
    Para {
        align: Align,
        pre: bool,
        heading: u8,
        bg: Option<Color>,
    },
    Quote,
    List {
        ordered: bool,
        start: u32,
    },
    Item,
    Table,
    Row,
    Cell {
        header: bool,
        colspan: usize,
        align: Align,
        bg: Option<Color>,
    },
}
