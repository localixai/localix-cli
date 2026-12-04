//! What a component holds, as rows: its parts one under another with the air a page puts between
//! them (a caption keeps to what it is under, a field to its question, the boxes of one list to
//! each other; other parts have a blank row between). A part is a component, a block of logic, a
//! Markdown block, or a run of inlines read as one paragraph; Markdown is drawn by the answer's
//! own renderer, with each `{value}` written as its text.

use flowdown::{Kind, Node};
use ratatui::text::{Line, Span};

use super::Widgets;
use super::layout::Rows;
use crate::markdown;
use crate::wrap::fit;

/// A part of what a component holds.
#[derive(Clone)]
pub(super) enum Part<'d> {
    Block(Node<'d>),
    Inlines(Vec<Node<'d>>),
}

/// Whether `node` stands on rows of its own.
fn is_block(node: Node<'_>) -> bool {
    match node.kind() {
        Kind::Component => node.name() != "badge",
        Kind::Text
        | Kind::SoftBreak
        | Kind::HardBreak
        | Kind::Emphasis
        | Kind::Strong
        | Kind::Strike
        | Kind::Code
        | Kind::Link
        | Kind::Image
        | Kind::Html
        | Kind::Math
        | Kind::FootnoteRef
        | Kind::Value
        | Kind::Color { .. } => false,
        Kind::Document
        | Kind::Paragraph
        | Kind::Heading(_)
        | Kind::Rule
        | Kind::Quote
        | Kind::List { .. }
        | Kind::Item(_)
        | Kind::CodeBlock
        | Kind::HtmlBlock
        | Kind::Table
        | Kind::Row { .. }
        | Kind::Cell(_)
        | Kind::Callout(_)
        | Kind::Steps
        | Kind::Tabs
        | Kind::Tab
        | Kind::Stats
        | Kind::Pros
        | Kind::Cons
        | Kind::Details
        | Kind::Sources
        | Kind::MathBlock
        | Kind::Footnotes
        | Kind::Footnote
        | Kind::Logic
        | Kind::Branch => true,
    }
}

/// `node`'s children as parts: inlines next to each other made one, blank ones left out.
pub(super) fn parts(node: Node<'_>) -> Vec<Part<'_>> {
    let mut out = vec![];
    let mut run = vec![];
    for child in node.children() {
        if is_block(child) {
            close(&mut run, &mut out);
            out.push(Part::Block(child));
        } else {
            run.push(child);
        }
    }
    close(&mut run, &mut out);
    out
}

/// A run of inlines ended: a part, unless it holds only spaces.
fn close<'d>(run: &mut Vec<Node<'d>>, out: &mut Vec<Part<'d>>) {
    let blank = run
        .iter()
        .all(|n| n.kind() == Kind::Text && n.text().trim().is_empty());
    let taken = std::mem::take(run);
    if !blank {
        out.push(Part::Inlines(taken));
    }
}

/// The parts of `node` that draw, for a row or a grid: a `<state>` takes no column.
pub(super) fn shown_children(node: Node<'_>) -> Vec<Part<'_>> {
    parts(node)
        .into_iter()
        .filter(|part| !matches!(part, Part::Block(n) if matches!(n.name(), "state" | "let")))
        .collect()
}

/// A part's name for the air around it: a component's, what a loop repeats, a block's kind.
fn kind_of(part: &Part<'_>) -> &'static str {
    let Part::Block(node) = part else {
        return "paragraph";
    };
    let kind = node.kind();
    if kind == Kind::Component {
        leak(node.name())
    } else if kind == Kind::Logic {
        node.first()
            .and_then(|branch| branch.children().find(|n| n.kind() == Kind::Component))
            .map_or("logic", |n| leak(n.name()))
    } else if matches!(kind, Kind::Heading(_)) {
        "heading"
    } else if kind == Kind::Paragraph {
        "paragraph"
    } else {
        "block"
    }
}

/// A component's name among the ones the air rules name; any other is a block.
fn leak(name: &str) -> &'static str {
    const NAMED: [&str; 12] = [
        "input",
        "textarea",
        "slider",
        "radio-group",
        "checkbox",
        "switch",
        "progress",
        "chart",
        "radio",
        "title",
        "caption",
        "button",
    ];
    NAMED.into_iter().find(|n| *n == name).unwrap_or("block")
}

/// Whether `next` keeps to `before` with no blank row between.
fn tight(before: &str, next: &str) -> bool {
    const FIELDS: [&str; 8] = [
        "input",
        "textarea",
        "slider",
        "radio-group",
        "checkbox",
        "switch",
        "progress",
        "chart",
    ];
    const CHOICES: [&str; 3] = ["checkbox", "radio", "switch"];
    const HEADS: [&str; 4] = ["title", "caption", "paragraph", "heading"];
    next == "caption"
        || next == "progress"
        || (before == "caption" && next == "title")
        || (HEADS.contains(&before) && FIELDS.contains(&next))
        || (CHOICES.contains(&before) && CHOICES.contains(&next))
        || (before == "radio-group" && next == "input")
}

/// What `node` holds, one part under another at `width`.
pub(super) fn stacked(w: &mut Widgets, node: Node<'_>, width: usize) -> Rows {
    let mut out: Rows = vec![];
    let mut before: Option<&str> = None;
    for part in parts(node) {
        let rows = one(w, &part, width);
        if rows.is_empty() {
            continue;
        }
        let kind = kind_of(&part);
        if before.is_some_and(|before| !tight(before, kind)) {
            out.push(Line::default());
        }
        out.extend(rows);
        before = Some(kind);
    }
    out
}

/// One part as rows at `width`.
pub(super) fn one(w: &mut Widgets, part: &Part<'_>, width: usize) -> Rows {
    match part {
        Part::Block(node) if matches!(node.kind(), Kind::Component | Kind::Logic) => {
            super::draw::component(*node, width, w)
        }
        Part::Block(node) => markdown::part(*node, width, w),
        Part::Inlines(nodes) => markdown::inlines(nodes, width, w),
    }
}

/// What `node` holds as one row: a button's label, a box's words.
pub(super) fn line(w: &mut Widgets, node: Node<'_>, width: usize) -> Line<'static> {
    let nodes: Vec<Node<'_>> = node.children().collect();
    let rows = markdown::inlines(&nodes, width.max(1) * 4, w);
    Line::from(
        rows.into_iter()
            .flat_map(|row| row.spans)
            .collect::<Vec<Span<'static>>>(),
    )
}

/// The text `node` holds, read without recursion and wrapped to `width`: what a component too
/// deep to draw shows.
pub(super) fn text(node: Node<'_>, width: usize) -> Rows {
    let mut words = vec![];
    let mut todo = vec![node];
    while let Some(next) = todo.pop() {
        if next.kind() == Kind::Text {
            words.push(next.text());
        }
        let at = todo.len();
        todo.extend(next.children());
        todo[at..].reverse();
    }
    let text = words
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return vec![];
    }
    fit(Line::from(text), width.max(1))
}
