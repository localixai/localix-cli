//! The palette and how styled lines reach a terminal. Colour carries meaning only: dim for what is
//! secondary, bold for what the person typed, green for done, red for failed, yellow for what
//! waits on the person, cyan for code. The 16 ANSI colours, so the terminal's theme picks the
//! shades. A line goes out as ANSI, or as plain text where colour is off.

use std::fmt::Write as _;
use std::io::IsTerminal;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;

/// The font of Windows' own console draws a box for the signs it has not: there these are others.
/// The tests read one screen on every system.
const PLAIN: bool = cfg!(all(windows, not(any(test, feature = "testing"))));
/// Where the next letter of a search goes.
pub(crate) const CARET: &str = if PLAIN { "_" } else { "▏" };
/// Before what waits to be sent.
pub(crate) const RETURN: &str = if PLAIN { "»" } else { "⏎" };
/// An answer checked.
pub(crate) const CHECKED: &str = if PLAIN { "[x] " } else { "[✔] " };
/// What stands before the person's words and the row chosen.
pub(crate) const POINTER: &str = if PLAIN { "› " } else { "❯ " };

pub(crate) fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}
pub(crate) fn bold() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}
pub(crate) fn done() -> Style {
    Style::new().fg(Color::Green)
}
pub(crate) fn failed() -> Style {
    Style::new().fg(Color::Red)
}
pub(crate) fn waiting() -> Style {
    Style::new().fg(Color::Yellow)
}
pub(crate) fn code() -> Style {
    Style::new().fg(Color::Cyan)
}

/// `style` with a mark the terminal never draws (blinking, which `put` does not write): what is
/// marked is found again in the rows drawn, as the control the keyboard is on.
pub(crate) fn marked(style: Style) -> Style {
    style.add_modifier(Modifier::SLOW_BLINK)
}

/// Whether `style` holds the mark of `marked`.
pub(crate) fn is_marked(style: Style) -> bool {
    style.add_modifier.contains(Modifier::SLOW_BLINK)
}

/// Whether colour goes to a stream: `CLICOLOR_FORCE` wins, then `NO_COLOR` (set to anything) and
/// `TERM=dumb` turn it off, then a terminal turns it on.
fn colour(terminal: bool, var: &dyn Fn(&str) -> Option<String>) -> bool {
    let forced = var("CLICOLOR_FORCE").is_some_and(|v| !v.is_empty() && v != "0");
    let plain = var("NO_COLOR").is_some_and(|v| !v.is_empty());
    let off = plain || var("TERM").as_deref() == Some("dumb");
    forced || (terminal && !off)
}

/// Colour for `stream`: stderr where the trace goes, stdout where the answer goes.
pub(crate) fn colour_on(stream: &impl IsTerminal) -> bool {
    let terminal = stream.is_terminal() && super::terminal::draws();
    colour(terminal, &|name| std::env::var(name).ok())
}

/// `line` as the terminal draws it: SGR codes around each styled span, or plain text.
#[cfg(any(test, feature = "testing"))]
fn ansi(line: &Line, colour: bool) -> String {
    let mut out = String::new();
    put(&mut out, line, colour);
    out
}

/// `line` without its styles.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn plain(line: &Line) -> String {
    ansi(line, false)
}

/// `lines` as the terminal draws them, each ending in a newline.
pub(crate) fn rows(lines: &[Line], colour: bool) -> String {
    let mut out = String::new();
    for line in lines {
        put(&mut out, line, colour);
        out.push('\n');
    }
    out
}

/// `line` as the terminal draws it, written onto `out`: no text of its own per line or span.
/// Any stray control or reordering character is escaped here as a last line of defence so no raw
/// escape sequence can reach the terminal.
pub(crate) fn put(out: &mut String, line: &Line, colour: bool) {
    for span in &line.spans {
        let start = out.len();
        if colour {
            sgr(out, line.style.patch(span.style));
        }
        let content: std::borrow::Cow<'_, str> = match crate::printable::is_printable(&span.content)
        {
            true => std::borrow::Cow::Borrowed(&span.content),
            false => std::borrow::Cow::Owned(crate::printable::printable(&span.content)),
        };
        if out.len() == start {
            out.push_str(&content);
        } else {
            let _ = write!(out, "m{content}\x1b[0m");
        }
    }
}

/// The SGR codes of `style` onto `out`, after `\x1b[` and with `;` between them; nothing for
/// none.
fn sgr(out: &mut String, style: Style) {
    let set = style.add_modifier - style.sub_modifier;
    let modifiers = [
        (Modifier::BOLD, "1"),
        (Modifier::DIM, "2"),
        (Modifier::ITALIC, "3"),
        (Modifier::UNDERLINED, "4"),
        (Modifier::REVERSED, "7"),
        (Modifier::CROSSED_OUT, "9"),
    ];
    // The palette's colours; any other is the terminal's own.
    let named = [
        (Color::Red, "31"),
        (Color::Green, "32"),
        (Color::Yellow, "33"),
        (Color::Cyan, "36"),
    ];
    let on = (modifiers.into_iter()).filter_map(|(flag, code)| set.contains(flag).then_some(code));
    let fg = (named.into_iter()).filter_map(|(fg, code)| (style.fg == Some(fg)).then_some(code));
    for (at, code) in on.chain(fg).enumerate() {
        out.push_str(if at == 0 { "\x1b[" } else { ";" });
        out.push_str(code);
    }
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod tests;
