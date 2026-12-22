//! An answer drawn with its components (Generative Markdown): read with the tags the catalog
//! names, each component and block of logic drawn by `widgets`, which draws the Markdown inside
//! them with this renderer again, each `{value}` written as its text where it stands.

use flowdown::{Kind, Node};
use flowdown_widgets::{Catalog, Sections};
use ratatui::text::Line;

use super::inline::{self, Lines};
use super::{Renderer, Start, Under};
use crate::printable::{is_printable, printable};
use crate::widgets::{self, Widgets};

type Rows = Vec<Line<'static>>;

impl<'w> Renderer<'w> {
    pub(super) fn new(width: usize, widgets: Option<&'w mut Widgets>) -> Self {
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
    /// A component or a block of logic, drawn by the answer's components where it has them, and
    /// as what it holds where it has none.
    pub(super) fn component(&mut self, node: Node<'_>) {
        let room = self.room();
        let Some(w) = self.widgets.as_deref_mut() else {
            return self.blocks(node, Under::Blocks);
        };
        let rows = widgets::component(node, room, w);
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
        match self.widgets.as_deref() {
            Some(w) => Lines::valued(values(node.children(), w)),
            None => Lines::new(),
        }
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

/// An answer drawn: its rows, where each top-level block begins, and where the first that holds
/// a component begins, from which its values may change.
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
    let catalog = Catalog::new(Sections::all());
    let doc = flowdown::parse_widgets(text, &catalog.widgets());
    w.begin();
    let mut out = Renderer::new(width.max(8), Some(w));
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

/// One Markdown block inside a component, at `width`.
pub(crate) fn part(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let mut out = Renderer::new(width.max(1), Some(w));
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
    let mut out = Renderer::new(width.max(1), Some(w));
    for line in lines {
        out.put(&Line::from(line));
    }
    out.rows
}
