//! flowdown's components as terminal rows: panels in rounded frames, rows and grids in columns,
//! titles in bold and captions dim, figures as numbers and bars (`figures.rs`), controls
//! (`controls.rs`). What a component holds is drawn by the answer's own Markdown renderer
//! (`parts.rs`), so Markdown inside a card reads as it does anywhere.

use flowdown::{Kind, Node};
use flowdown_widgets::{Logic, Value, binding};
use ratatui::style::{Color, Style};

use super::controls::{self, Choice};
use super::layout::{Rows, besides, columns, divider, framed, led, restyled, shifted, widest};
use super::{Widgets, buttons, figures, parts};
use crate::style;

/// The deepest components draw in one another; deeper, what they hold is its text.
const MAX_NESTED: usize = 12;

/// `node`, a component or a block of logic, as rows at most `width` wide.
pub(crate) fn component(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    if w.at.depth >= MAX_NESTED {
        return parts::text(node, width);
    }
    w.at.depth += 1;
    let rows = one(node, width.max(1), w);
    w.at.depth -= 1;
    rows
}

fn one(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    if node.kind() == Kind::Logic {
        return logic(node, width, w);
    }
    match node.name() {
        "state" | "let" => {
            w.reply.declare(node, &w.at.locals);
            vec![]
        }
        "card" => {
            let wide = match shown(w, node, "size").as_deref() {
                Some("sm") => width.min(40),
                Some("md") => width.min(60),
                Some(_) | None => width,
            };
            let rows = parts::stacked(w, node, wide.saturating_sub(4));
            framed(rows, wide, style::dim(), false)
        }
        "row" => row(node, width, w),
        "grid" => grid(node, width, w),
        "divider" => divider(width),
        "title" => aligned(
            restyled(parts::stacked(w, node, width), style::bold()),
            w,
            node,
            width,
        ),
        "caption" => aligned(
            restyled(parts::stacked(w, node, width), style::dim()),
            w,
            node,
            width,
        ),
        "metric" => aligned(figures::metric(w, node), w, node, width),
        "progress" => figures::progress(w, node, width),
        "chart" => figures::chart(w, node, width),
        "radio-group" => {
            let name = bound(w, node);
            w.at.groups.push(name);
            let rows = parts::stacked(w, node, width);
            w.at.groups.pop();
            rows
        }
        "form" => form(node, width, w),
        "slider" => controls::slider(w, node, width),
        "input" => controls::field(w, node, width, false),
        "textarea" => controls::field(w, node, width, true),
        "radio" => controls::choice(w, node, width, Choice::Radio),
        "checkbox" => controls::choice(w, node, width, Choice::Checkbox),
        "switch" => controls::choice(w, node, width, Choice::Switch),
        "button" => buttons::button(w, node, width),
        "pressable" => buttons::pressable(w, node, width),
        // `col`, `grid-item`, and a name of no component: what it holds.
        _ => parts::stacked(w, node, width),
    }
}

/// The attribute `key` of `node`, computed where the drawer stands.
pub(super) fn attr(w: &Widgets, node: Node<'_>, key: &str) -> Option<Value> {
    w.reply.attribute(node, key, &w.at.locals)
}

/// The attribute `key` as text, as a page shows it.
pub(super) fn shown(w: &Widgets, node: Node<'_>, key: &str) -> Option<String> {
    attr(w, node, key).map(|value| value.shown())
}

/// An attribute's number, or `or` when it has none.
pub(super) fn number(w: &Widgets, node: Node<'_>, key: &str, or: f64) -> f64 {
    let n = attr(w, node, key).map_or(or, |v| v.number());
    if n.is_finite() && n != 0.0 { n } else { or }
}

/// The name `node` is bound to.
pub(super) fn bound(w: &Widgets, node: Node<'_>) -> Option<String> {
    attr(w, node, "bind").and_then(|v| binding(&v).map(str::to_owned))
}

/// A hue a reply names, as the terminal's colour: its 16 colours, so the theme picks the shade.
pub(crate) fn hue(name: &str) -> Option<Style> {
    let colour = match name {
        "red" => Color::Red,
        "orange" | "yellow" => Color::Yellow,
        "green" => Color::Green,
        "teal" | "blue" => Color::Cyan,
        "purple" | "pink" => Color::Magenta,
        "gray" => return Some(style::dim()),
        _ => return None,
    };
    Some(Style::new().fg(colour))
}

/// A count of columns as a number.
pub(super) fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// A share of columns, rounded, as a count: never negative, never past what a row holds.
pub(super) fn cells(x: f64) -> usize {
    let x = if x.is_finite() {
        x.clamp(0.0, 10_000.0)
    } else {
        0.0
    };
    format!("{x:.0}").parse().unwrap_or(0)
}

/// Rows set to the end of `width` (`align=end`) or its middle; as they are otherwise.
fn aligned(rows: Rows, w: &Widgets, node: Node<'_>, width: usize) -> Rows {
    let align = shown(w, node, "align");
    let lead = |row: &ratatui::text::Line<'static>| {
        let room = width.saturating_sub(crate::wrap::line_width(row));
        match align.as_deref() {
            Some("end") => room,
            Some("center") => room / 2,
            Some(_) | None => 0,
        }
    };
    rows.into_iter()
        .map(|row| {
            let by = lead(&row);
            shifted(row, by)
        })
        .collect()
}

/// A loop's or a choice's branches: the first drawn when it holds, or once for each item.
fn logic(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let mut branches = node.children();
    let (then, otherwise) = (branches.next(), branches.next());
    let draw = |w: &mut Widgets, branch: Option<Node<'_>>| {
        branch.map_or_else(Vec::new, |branch| parts::stacked(w, branch, width))
    };
    let (items, item, index) = match w.reply.logic(node, &w.at.locals) {
        Logic::If(on) => return draw(w, if on { then } else { otherwise }),
        Logic::Each { items, item, index } => (items, item, index),
    };
    if items.is_empty() {
        return draw(w, otherwise);
    }
    let outer = w.at.locals.clone();
    let mut drawn = vec![];
    for (at, value) in items.into_iter().enumerate() {
        let mut locals = outer.with(&item, value);
        if let Some(index) = &index {
            locals = locals.with(index, Value::Number(count(at)));
        }
        w.at.locals = locals;
        drawn.push(draw(w, then));
    }
    w.at.locals = outer;
    // Items of one row each are a list; taller ones have air between them.
    let apart = drawn.iter().any(|rows| rows.len() > 1);
    let mut out = vec![];
    for (at, rows) in drawn.into_iter().enumerate() {
        if apart && at > 0 {
            out.push(ratatui::text::Line::default());
        }
        out.extend(rows);
    }
    out
}

/// Children side by side: as wide as they are (buttons, badges, `justify`), or in equal columns.
fn row(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let kids = parts::shown_children(node);
    let justify = shown(w, node, "justify");
    let pressed = |kid: &parts::Part<'_>| matches!(kid, parts::Part::Block(n) if matches!(n.name(), "button" | "badge"));
    if justify.is_some() || kids.iter().all(pressed) {
        let before = (w.drawing.len(), w.at.submits.len());
        let cells: Vec<Rows> = kids
            .iter()
            .map(|kid| parts::one(w, kid, width))
            .filter(|rows| !rows.is_empty())
            .collect();
        let widths: Vec<usize> = cells.iter().map(|cell| widest(cell)).collect();
        let gaps = 2 * cells.len().saturating_sub(1);
        let free = width.saturating_sub(widths.iter().sum());
        if free >= gaps {
            let between = cells.len().saturating_sub(1).max(1);
            let gap = match justify.as_deref() {
                Some("between") if cells.len() > 1 => free / between,
                Some(_) | None => 2,
            };
            let lead = match justify.as_deref() {
                Some("end") => free - gaps,
                Some("center") => (free - gaps) / 2,
                Some(_) | None => 0,
            };
            return led(besides(&cells, &widths, gap), lead);
        }
        // Drawn only to be measured: the controls and the forms that count are those drawn below.
        w.drawing.truncate(before.0);
        w.at.submits.truncate(before.1);
    }
    let each = columns(kids.len(), width, 3, 12);
    let Some(each) = each.filter(|&each| whole(w, &kids, each)) else {
        return parts::stacked(w, node, width);
    };
    let cells: Vec<Rows> = kids
        .iter()
        .map(|kid| parts::one(w, kid, each))
        .filter(|rows| !rows.is_empty())
        .collect();
    besides(&cells, &vec![each; cells.len()], 3)
}

/// Whether each button of `kids` keeps its words and its `]` in a column `each` wide.
fn whole(w: &mut Widgets, kids: &[parts::Part<'_>], each: usize) -> bool {
    kids.iter()
        .all(|kid| buttons::widest_in(w, kid, each) <= each)
}

/// Grid items, `columns` to a row of the grid, each with the air of a page between.
fn grid(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let wanted = attr(w, node, "columns").map_or(2.0, |v| v.number());
    let count = cells(if wanted.is_finite() { wanted } else { 2.0 }).clamp(1, 12);
    let gap = 2;
    let items = parts::shown_children(node);
    let one = columns(count, width, gap, 4)
        .filter(|&one| whole(w, &items, one))
        .unwrap_or(width);
    let per = ((width + gap) / (one + gap)).clamp(1, count);
    let lead = width.saturating_sub(per * one + gap * (per - 1)) / 2;
    w.at.wide += 1;
    let mut out: Rows = vec![];
    for (at, chunk) in items.chunks(per).enumerate() {
        let drawn: Vec<Rows> = chunk.iter().map(|item| parts::one(w, item, one)).collect();
        if at > 0 && drawn.iter().any(|cell| cell.len() > 1) {
            out.push(ratatui::text::Line::default());
        }
        out.extend(led(besides(&drawn, &vec![one; drawn.len()], gap), lead));
    }
    w.at.wide -= 1;
    out
}

/// A form: its fields; its submit runs `onsubmit` once, and the answered form is drawn dim.
fn form(node: Node<'_>, width: usize, w: &mut Widgets) -> Rows {
    let at = w.at.submits.len();
    let action = w.reply.action(node, "onsubmit", &w.at.locals);
    w.at.submits.push(action);
    w.at.forms.push(at);
    w.at.wide += 1;
    let rows = parts::stacked(w, node, width);
    w.at.wide -= 1;
    w.at.forms.pop();
    if w.sent.contains(&at) {
        restyled(rows, style::dim())
    } else {
        rows
    }
}
