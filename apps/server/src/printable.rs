//! Text from the model or a tool, made safe and flat where the server shows it itself (an
//! approval at the terminal, a session's title and list): control characters and reordering
//! marks are escaped, text put on one line, clipped and cut to columns. The interface keeps its
//! own (`tui::printable`): it knows nothing of the server (L7).

use unicode_width::UnicodeWidthChar;

/// `text` on one line: its runs of white space (newlines too) each one space, its ends bare.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text`'s first `chars` characters, with `…` when that left something out.
pub(crate) fn clipped(text: &str, chars: usize) -> String {
    let mut shown: String = text.chars().take(chars).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    shown
}

/// `text` cut to `columns` as a terminal counts them (a wide character takes two), ending in `…`
/// when cut: a saved step's detail is cut so, and its bytes stay as they were.
pub(crate) fn cut(text: &str, columns: usize) -> String {
    let width = |c: char| c.width().unwrap_or(0);
    if text.chars().map(width).sum::<usize>() <= columns {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = width(c);
        if used + w + 1 > columns {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// `text` with every control character and every reordering mark escaped.
pub(crate) fn printable(text: &str) -> String {
    escaped(text, &[])
}

/// The same for text whose layout is part of it (a command that writes a file): its line breaks and
/// tabs stay, as neither redraws what is before it.
pub(crate) fn laid_out(text: &str) -> String {
    escaped(text, &['\n', '\t'])
}

/// `text` with what could redraw it escaped, but for the characters in `kept`.
fn escaped(text: &str, kept: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let reorders = matches!(
            c,
            '\u{061c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
        );
        match (c.is_control() && !kept.contains(&c)) || reorders {
            true => out.extend(c.escape_default()),
            false => out.push(c),
        }
    }
    out
}

/// Neutralize case-insensitive `</tag` sequences inside untrusted data so it cannot break out of
/// its `<tag>...</tag>` envelope (C5).
pub(crate) fn escape_close(text: &str, tag: &str) -> String {
    let needle_lower = format!("</{}", tag.to_ascii_lowercase());
    let lower = text.to_ascii_lowercase();
    if !lower.contains(&needle_lower) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut pos = 0;
    while let Some(rel) = lower.get(pos..).and_then(|rest| rest.find(&needle_lower)) {
        let hit = pos + rel;
        out.push_str(text.get(pos..hit).unwrap_or_default());
        out.push_str("<\\/");
        let end = hit + needle_lower.len();
        out.push_str(text.get(hit + 2..end).unwrap_or_default());
        pos = end;
    }
    out.push_str(text.get(pos..).unwrap_or_default());
    out
}

/// Escape attribute values placed inside `<tag attr="...">` envelopes (C5).
pub(crate) fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' | '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "printable_tests.rs"]
mod tests;
