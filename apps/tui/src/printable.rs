//! Text from the model or a tool, made safe to show at a terminal. A carriage return, an escape
//! sequence or a mark that reorders text could redraw what the person reads, so they would
//! approve one command and run another; each is shown as an escape instead (`\r`, `\u{1b}`).

/// `text` with every control character and every reordering mark escaped.
pub(crate) fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if redraws(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// What the person typed or pasted, as [`printable`] but for a tab: a space, as the prompt draws it.
pub(crate) fn typed(text: &str) -> String {
    printable(&text.replace('\t', " "))
}

/// Whether `text` holds nothing [`printable`] would escape.
pub(crate) fn is_printable(text: &str) -> bool {
    !text.contains(redraws)
}

/// Whether `c` could redraw what the person reads or hide text from them.
pub(crate) fn redraws(c: char) -> bool {
    c.is_control() || reorders(c)
}

/// The bidirectional marks, line separators and invisible spoofing characters that change or hide
/// how text is shown.
fn reorders(c: char) -> bool {
    matches!(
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
    )
}

#[cfg(test)]
#[path = "printable_tests.rs"]
mod tests;
