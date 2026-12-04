//! Where each top-level block begins, and each part of the one being drawn, for an answer that
//! grows: a block taller than the screen cannot wait in the live area whole. In a list, a quote, a
//! callout, steps, tabs, details, sources, the case for and against, and a fence of code (a line
//! at a time; not a file tree, whose columns its last line may move), a part is final once a later
//! one has begun, as a top-level block is once a later one has (`answer.rs`).

use flowdown::{Kind, Node};
use ratatui::text::Line;

use super::{Renderer, Start};

/// The parts of the top-level block being drawn, as rows.
#[derive(Default)]
pub(super) struct Parts {
    /// How deep in blocks the renderer is: the top-level ones are at 1.
    level: usize,
    /// The top-level block's parts are final once a later one begins.
    settles: bool,
    /// A part begins at the next row drawn.
    next: bool,
    /// The rows its parts begin at.
    pub(super) rows: Vec<usize>,
}

/// Whether the parts of `node`, drawn at the top level, are final once a later one begins.
fn settles(node: Node<'_>) -> bool {
    if node.kind() == Kind::CodeBlock {
        let language = node.info().split_whitespace().next().unwrap_or_default();
        return !["tree", "math", "mermaid"].contains(&language);
    }
    matches!(
        node.kind(),
        Kind::List { .. }
            | Kind::Quote
            | Kind::Callout(_)
            | Kind::Steps
            | Kind::Tabs
            | Kind::Details
            | Kind::Sources
            | Kind::Pros
            | Kind::Cons
            | Kind::Footnotes
    )
}

impl Renderer<'_> {
    /// `node` drawn as a block, one level deeper.
    pub(super) fn block(&mut self, node: Node<'_>) {
        self.parts.level += 1;
        if self.parts.level == 1 {
            self.parts.settles = settles(node);
        }
        self.drawn_block(node);
        self.parts.level -= 1;
    }

    /// A part of the top-level block begins with the next row drawn.
    pub(super) fn part(&mut self) {
        self.parts.next |= self.parts.level == 1;
    }

    /// A row, after the blank row asked for before it; where a top-level block or a part of one
    /// begins is noted at it.
    pub(super) fn emit(&mut self, row: Line<'static>) {
        let gap = self.gap.take().filter(|_| !self.rows.is_empty());
        let (parted, opening) = (gap.is_some(), std::mem::take(&mut self.opening));
        self.rows.extend(gap);
        let at = self.rows.len();
        if opening {
            self.starts.push(Start { row: at, parted });
            self.parts.rows.clear();
        }
        if std::mem::take(&mut self.parts.next) && self.parts.settles && !opening {
            self.parts.rows.push(at);
        }
        self.rows.push(row);
    }
}
