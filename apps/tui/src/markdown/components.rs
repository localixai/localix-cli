//! An answer drawn with its components (Generative Markdown): read with the tags the catalog
//! names, each component and block of logic drawn by `widgets`, which draws the Markdown inside
//! them with this renderer again, each `{value}` written as its text where it stands.

use std::sync::LazyLock;

use flowdown::{Kind, Node};
use flowdown_widgets::{Catalog, Sections};
use ratatui::text::Line;

/// Cached widget catalog: avoids rebuilding the full component catalog on every render frame.
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| Catalog::new(Sections::all()));

use super::inline::{self, Lines};
use super::{Renderer, Start, Under};
use crate::printable::{is_printable, printable};
use crate::widgets::{self, Widgets};
use crate::wrap::is_blank;

type Rows = Vec<Line<'static>>;

impl<'w> Renderer<'w> {
    pub(super) fn new(width: usize, widgets: &'w mut Widgets) -> Self {
        Self {
            width,
            rows: vec![],
            first: None,
            rest: Line::default(),
            gap: None,
            depth: 0,
            step: false,
            starts: vec![],
            opening: false,
            widgets,
            held: None,
            parts: super::settled::Parts::default(),
        }
    }
}

impl Renderer<'_> {
    /// A component or a block of logic, drawn by the answer's components.
    pub(super) fn component(&mut self, node: Node<'_>) {
        let rows = widgets::component(node, self.room(), self.widgets);
        let drew = !rows.is_empty();
        for mut row in rows {
            // A label or a value is the model's text too: made safe here, for every component.
            for span in &mut row.spans {
                if !is_printable(&span.content) {
                    span.content = printable(&span.content).into();
                }
            }
            self.exact(row);
        }
        if drew && self.held.is_none() {
            self.held = self.starts.last().copied();
        }
    }

    /// The lines a paragraph's inlines are written into, with the text of each `{value}` in it.
    pub(super) fn lines(&self, node: Node<'_>) -> Lines {
        self.lines_from(node.first())
    }

    /// The same, for `node` and the inlines after it.
    pub(super) fn lines_from(&self, node: Option<Node<'_>>) -> Lines {
        Lines::valued(values(inline::from(node), self.widgets))
    }
}

/// The text of each `{value}` among `nodes` and what they hold, in the order they are written.
fn values<'d>(nodes: impl Iterator<Item = Node<'d>>, w: &Widgets) -> Vec<String> {
    let mut out = vec![];
    let mut todo: Vec<Node<'d>> = nodes.collect();
    todo.reverse();
    while let Some(node) = todo.pop() {
        if node.kind() == Kind::Value {
            out.push(w.show(node.text()));
        }
        let at = todo.len();
        todo.extend(node.children());
        todo[at..].reverse();
    }
    out
}

/// An answer drawn: its rows, where each top-level block that draws any begins (one growing is
/// printed a block at a time, `answer.rs`), and where the first that holds a component begins,
/// from which its values may change.
pub(crate) struct Drawn {
    pub rows: Rows,
    pub starts: Vec<Start>,
    pub held: Option<Start>,
    /// Where the parts of the last top-level block begin, when they are final once a later one
    /// has begun (`markdown/settled.rs`).
    pub parts: Vec<usize>,
}

/// `text` drawn with its components, every part of Generative Markdown read, with `w`'s state.
/// The frame's controls are `w`'s once it is drawn.
pub(crate) fn drawn(text: &str, width: usize, w: &mut Widgets) -> Drawn {
    let doc = flowdown::parse_widgets(text, &CATALOG.widgets());
    w.begin();
    let mut out = Renderer::new(width.max(8), w);
    out.blocks(doc.root(), Under::Blocks);
    let Renderer {
        rows,
        starts,
        held,
        parts,
        ..
    } = out;
    w.end();
    let parts = parts.rows;
    Drawn {
        rows,
        starts,
        held,
        parts,
    }
}

/// The last rows of `text` drawn, `least` of them with words where it has so many: its last blocks
/// alone are drawn, so a text that grows is not wrapped from its first word to show its end. It is
/// read whole: what stands before a block says where it begins (a fence, a list) and what it names
/// (a link's address).
pub(crate) fn latest(text: &str, width: usize, least: usize) -> Rows {
    let doc = flowdown::parse_widgets(text, &CATALOG.widgets());
    let blocks: Vec<Node<'_>> = doc.blocks().collect();
    let component = |block: &Node<'_>| matches!(block.kind(), Kind::Component | Kind::Logic);
    // A component's values may be set by any block before it.
    if blocks.iter().any(component) {
        return drawn(text, width, &mut Widgets::default()).rows;
    }
    let (mut last, mut worded): (Vec<Rows>, usize) = (vec![], 0);
    for block in blocks.into_iter().rev() {
        if worded >= least {
            break;
        }
        let rows = part(block, width.max(8), &mut Widgets::default());
        worded += rows.iter().filter(|row| !is_blank(row)).count();
        if !rows.is_empty() {
            last.push(rows);
        }
    }
    last.reverse();
    last.join(&Line::default())
}

/// One Markdown block inside a component, at `width`.
pub(crate) fn part(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let mut out = Renderer::new(width.max(1), w);
    out.block(node);
    out.rows
}

/// Inlines next to each other inside a component, as one paragraph at `width`.
pub(crate) fn inlines(nodes: &[Node<'_>], width: usize, w: &mut Widgets) -> Rows {
    let mut lines = Lines::valued(values(nodes.iter().copied(), w));
    inline::each(
        nodes.iter().copied(),
        ratatui::style::Style::new(),
        &mut lines,
    );
    let mut out = Renderer::new(width.max(1), w);
    for line in lines {
        out.put(&Line::from(line));
    }
    out.rows
}
