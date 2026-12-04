//! Figures as a terminal draws them: a metric as its number in bold under its label, progress as
//! a bar of heavy and light rules, a chart as bars across, which a terminal draws exactly where a
//! line it could only draw roughly.

use flowdown::Node;
use flowdown_widgets::Value;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::Widgets;
use super::draw::{attr, cells, count, hue, shown};
use super::layout::{Rows, air, padded};
use crate::style;
use crate::wrap::width as columns_of;

fn hue_of(w: &Widgets, node: Node<'_>) -> Option<Style> {
    shown(w, node, "color").and_then(|name| hue(&name))
}

pub(super) fn metric(w: &Widgets, node: Node<'_>) -> Rows {
    let mut out = vec![];
    if let Some(label) = shown(w, node, "label") {
        out.push(Line::from(Span::styled(label, style::dim())));
    }
    let figure = shown(w, node, "value").unwrap_or_else(|| "—".into());
    let look = style::bold().patch(hue_of(w, node).unwrap_or_default());
    let mut row = vec![Span::styled(figure, look)];
    if let Some(unit) = shown(w, node, "unit") {
        row.push(Span::styled(format!(" {unit}"), style::dim()));
    }
    out.push(Line::from(row));
    out
}

pub(super) fn progress(w: &Widgets, node: Node<'_>, width: usize) -> Rows {
    let number = |key: &str, or: f64| {
        let n = attr(w, node, key).map_or(or, |v| v.number());
        if n.is_finite() && n != 0.0 { n } else { or }
    };
    let (value, max) = (number("value", 0.0), number("max", 100.0));
    let share = (value / max).clamp(0.0, 1.0);
    let mut out = vec![];
    if let Some(label) = shown(w, node, "label") {
        let tally = format!(
            "{} / {}",
            Value::Number(value).shown(),
            Value::Number(max).shown()
        );
        let gap = width
            .saturating_sub(columns_of(&label) + columns_of(&tally))
            .max(1);
        out.push(Line::from(vec![
            Span::styled(label, style::dim()),
            air(gap),
            Span::styled(tally, style::dim()),
        ]));
    }
    let room = width.max(4);
    let full = cells(share * count(room)).min(room);
    out.push(Line::from(vec![
        Span::styled("━".repeat(full), hue_of(w, node).unwrap_or_default()),
        Span::styled("─".repeat(room - full), style::dim()),
    ]));
    out
}

const EIGHTHS: [&str; 8] = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];

/// A chart as bars across, one for each point of `data`: its `x` a label, its `y` the length.
pub(super) fn chart(w: &Widgets, node: Node<'_>, width: usize) -> Rows {
    let data = attr(w, node, "data").unwrap_or(Value::Null);
    let x = shown(w, node, "x").unwrap_or_else(|| "x".into());
    let y = shown(w, node, "y").unwrap_or_else(|| "y".into());
    let y = y.split(',').next().unwrap_or("y").trim().to_owned();
    let points: Vec<(String, f64)> = data
        .as_list()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            let Value::Record(record) = item else {
                return None;
            };
            let v = record.get(&y).map_or(f64::NAN, Value::number);
            let label = record.get(&x).map(Value::shown).unwrap_or_default();
            v.is_finite().then_some((label, v))
        })
        .collect();
    if points.is_empty() {
        return vec![];
    }
    let unit = shown(w, node, "unit").map_or_else(String::new, |u| format!(" {u}"));
    let numbers: Vec<String> = points
        .iter()
        .map(|(_, v)| {
            format!(
                "{}{unit}",
                Value::Number((v * 100.0).round() / 100.0).shown()
            )
        })
        .collect();
    let label_width = points
        .iter()
        .map(|(l, _)| columns_of(l))
        .max()
        .unwrap_or(0)
        .min(14);
    let number_width = numbers.iter().map(|n| columns_of(n)).max().unwrap_or(0);
    let room = width.saturating_sub(label_width + number_width + 4).max(4);
    let top = points.iter().map(|(_, v)| v.abs()).fold(0.0, f64::max);
    let top = if top > 0.0 { top } else { 1.0 };
    let look = hue_of(w, node).unwrap_or_else(style::dim);
    let rows: Rows = points
        .iter()
        .zip(&numbers)
        .map(|((label, v), number)| {
            let eighths = cells(v.abs() / top * count(room) * 8.0);
            let tail = EIGHTHS.get(eighths % 8).copied().unwrap_or_default();
            let bar = format!("{}{tail}", "█".repeat(eighths / 8));
            let mut row = padded(
                Line::from(Span::styled(label.clone(), style::dim())),
                label_width,
            )
            .spans;
            row.extend([
                air(2),
                Span::styled(bar, look),
                Span::styled(format!(" {number}"), style::dim()),
            ]);
            Line::from(row)
        })
        .collect();
    rows
}
