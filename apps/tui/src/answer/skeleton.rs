//! A stand-in for what the model is still writing when it takes a while: a component whose tag is
//! long (a chart with its data, a state of many values), a table's row, a formula. Until its line
//! ends nothing of it can be drawn (`mend.rs` holds it back), so after [`AFTER`] a row in its place
//! shows that something comes, in the shape of what comes (bars for a chart, a track for a
//! slider), a light passing over it. A container opened with nothing in it yet (a card) shows one
//! at once, so no empty frame is drawn. The row is marked in the text drawn by a paragraph of its
//! own, [`MARK`] and the kind, so it stands where the thing will: inside the card it belongs to.

use std::time::{Duration, Instant};

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::motion::Motion;
use crate::wrap::width;

/// How long a line is held back before its stand-in shows: a component written quickly never
/// shows one, so nothing flickers.
pub(super) const AFTER: Duration = Duration::from_millis(300);

/// What marks the stand-in's place in the text drawn: a character of the private use area, which
/// a model's words do not hold.
pub(super) const MARK: char = '\u{E0F0}';

/// The columns a stand-in takes at most.
const WIDEST: usize = 28;

/// `mended` with a stand-in for a `kind` after it, a paragraph of its own.
pub(super) fn marked(mended: &str, kind: &str) -> String {
    format!("{}\n\n{MARK}{kind}\n", mended.trim_end())
}

/// What a line held back is the start of: a component's name, `table` or `formula`; `None` for
/// a line that is none of these.
pub(super) fn kind(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if let Some(tag) = line.strip_prefix('<') {
        let end = tag.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
        let name = tag.get(..end.unwrap_or(tag.len())).unwrap_or_default();
        return (!name.is_empty()).then_some(name);
    }
    if line.starts_with('|') {
        return Some("table");
    }
    line.starts_with("$$").then_some("formula")
}

/// Whether a line after `before` starts a block of its own, so a stand-in in its place leaves
/// what comes before it as it is: after a blank line, after a component's tag, or first.
pub(super) fn apart(before: &str) -> bool {
    let before = before.strip_suffix('\n').unwrap_or(before);
    let last = before.rsplit('\n').next().unwrap_or_default().trim();
    before.trim().is_empty() || last.is_empty() || last.starts_with('<')
}

/// Whether `text` ends with a container opened and nothing in it yet: `<card>`, `<row gap=1>`.
pub(super) fn empty_container(text: &str) -> bool {
    let last = text
        .trim_end()
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .trim();
    let tag = last.strip_prefix('<').and_then(|tag| tag.strip_suffix('>'));
    tag.is_some_and(|tag| !tag.starts_with('/') && !tag.ends_with('/') && !tag.is_empty())
}

/// `rows` with the stand-in marked in them drawn, the light on it since `since`.
pub(super) fn drawn(rows: &mut [Line<'static>], since: Instant, now: Instant, motion: Motion) {
    for row in rows {
        let Some(at) = row
            .spans
            .iter()
            .position(|span| span.content.starts_with(MARK))
        else {
            continue;
        };
        let kind = row.spans[at]
            .content
            .trim_start_matches(MARK)
            .trim()
            .to_owned();
        // The padding after it is its room too: inside a frame, up to the frame's edge.
        let mut room = width(&row.spans[at].content);
        let padding = row
            .spans
            .get(at + 1)
            .is_some_and(|span| span.content.trim().is_empty());
        if padding {
            room += width(&row.spans[at + 1].content);
        }
        let shape = shape(&kind, room.min(WIDEST));
        let mut spans = motion.shimmer(&shape, Style::new(), since, now);
        spans.push(Span::raw(" ".repeat(room.saturating_sub(width(&shape)))));
        let end = at + 1 + usize::from(padding);
        row.spans.splice(at..end, spans);
    }
}

/// The stand-in for a `kind`, `columns` wide at most.
fn shape(kind: &str, columns: usize) -> String {
    let fill = |pattern: &str| pattern.chars().cycle().take(columns).collect::<String>();
    match kind {
        "chart" | "progress" => fill("▃▅▂▇▄▆"),
        "slider" => {
            let half = columns / 2;
            format!(
                "{}●{}",
                "━".repeat(half),
                "─".repeat(columns.saturating_sub(half + 1))
            )
        }
        "metric" => "— —".to_owned(),
        "button" | "pressable" => "[ ··· ]".to_owned(),
        _ => fill("━"),
    }
}

#[cfg(test)]
#[path = "skeleton_tests.rs"]
mod tests;
