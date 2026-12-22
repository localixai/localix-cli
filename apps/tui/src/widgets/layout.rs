//! Rows laid out the way components lay out a page: a panel inside a rounded frame, children side
//! by side in columns, text centred or pushed apart. Every row stays within its width, counted in
//! the columns a terminal gives each character, so a Greek word and an emoji line up as Latin does.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::style;
use crate::wrap::{fit, line_width};

pub(super) type Rows = Vec<Line<'static>>;

/// `count` spaces.
pub(super) fn air(count: usize) -> Span<'static> {
    Span::raw(" ".repeat(count))
}

/// `line` cut to `width` and filled with spaces to it: a cell of a column.
pub(super) fn padded(line: Line<'static>, width: usize) -> Line<'static> {
    let mut row = fit(line, width.max(1))
        .into_iter()
        .next()
        .unwrap_or_default();
    let room = width.saturating_sub(line_width(&row));
    if room > 0 {
        row.spans.push(air(room));
    }
    row
}

/// `line` set in the middle of `width`.
pub(super) fn centred(mut line: Line<'static>, width: usize) -> Line<'static> {
    let left = width.saturating_sub(line_width(&line)) / 2;
    line.spans.insert(0, air(left));
    padded(line, width)
}

/// Every span of `rows` drawn with `over` laid on its style: a title's weight, a caption's dimness.
pub(super) fn restyled(rows: Rows, over: Style) -> Rows {
    rows.into_iter()
        .map(|row| {
            let spans = row.spans.into_iter().map(|span| {
                let style = span.style.patch(over);
                span.style(style)
            });
            Line::from(spans.collect::<Vec<_>>())
        })
        .collect()
}

/// The widest of `rows`.
pub(super) fn widest(rows: &[Line<'static>]) -> usize {
    rows.iter().map(line_width).max().unwrap_or(0)
}

/// `rows` inside a rounded frame `width` wide, one column of air on each side. `edge` is how the
/// frame is drawn: dim for a panel, the focus colour for what the keyboard is on.
pub(super) fn framed(rows: Rows, width: usize, edge: Style, centre: bool) -> Rows {
    let inner = width.saturating_sub(4).max(1);
    let line = "─".repeat(inner + 2);
    let mut out = vec![Line::from(Span::styled(format!("╭{line}╮"), edge))];
    for row in rows {
        let mut made = vec![Span::styled("│ ", edge)];
        let body = if centre {
            centred(row, inner)
        } else {
            padded(row, inner)
        };
        made.extend(body.spans);
        made.push(Span::styled(" │", edge));
        out.push(Line::from(made));
    }
    out.push(Line::from(Span::styled(format!("╰{line}╯"), edge)));
    out
}

/// Cells side by side, each `widths[i]` wide, `gap` columns apart; a cell shorter than the others
/// is filled with blank rows, so every row of the result is as wide as all of them.
pub(super) fn besides(cells: &[Rows], widths: &[usize], gap: usize) -> Rows {
    let height = cells.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![];
    for y in 0..height {
        let mut row = vec![];
        for (index, (cell, width)) in cells.iter().zip(widths).enumerate() {
            if index > 0 {
                row.push(air(gap));
            }
            let line = cell.get(y).cloned().unwrap_or_default();
            row.extend(padded(line, *width).spans);
        }
        // A terminal copies what it shows: no spaces at the end of a row.
        while row
            .last()
            .is_some_and(|span| span.content.trim().is_empty())
        {
            row.pop();
        }
        out.push(Line::from(row));
    }
    out
}

/// How wide each of `count` columns across `width` is, `gap` apart; none when that is narrower
/// than `least`.
pub(super) fn columns(count: usize, width: usize, gap: usize, least: usize) -> Option<usize> {
    let used = gap * count.saturating_sub(1);
    let each = width.saturating_sub(used).checked_div(count)?;
    (each >= least).then_some(each)
}

/// `rows` moved right by `lead` columns.
pub(super) fn led(rows: Rows, lead: usize) -> Rows {
    rows.into_iter().map(|row| shifted(row, lead)).collect()
}

/// `row` moved right by `lead` columns; an empty one holds no air.
pub(super) fn shifted(mut row: Line<'static>, lead: usize) -> Line<'static> {
    if lead > 0 && !row.spans.is_empty() {
        row.spans.insert(0, air(lead));
    }
    row
}

/// A rule across `width`.
pub(super) fn divider(width: usize) -> Rows {
    vec![Line::from(Span::styled("─".repeat(width), style::dim()))]
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
