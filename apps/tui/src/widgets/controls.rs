//! The controls a person works from the keyboard: Tab walks them, the arrows move a slider, Space
//! and Enter press, tick and choose, and a field takes what is typed. The one with the focus is
//! drawn in the accent (cyan), a pressed button's plate swapped to the ground's colours. Inside a
//! form already sent a control is drawn as answered and takes no keys.

use flowdown::Node;
use flowdown_widgets::Value;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::layout::{Rows, air};
use super::{Control, Key, Widgets, draw, parts};
use crate::style;
use crate::wrap::{line_width, wrap};

/// What the keyboard is on: in the focus colour, marked so a tall answer can be shown around it.
pub(super) fn focus() -> Style {
    style::marked(style::code())
}

fn pressing(key: Key) -> bool {
    matches!(key, Key::Enter | Key::Space)
}

/// What `key` does to `control`: true when it changed anything.
pub(super) fn key(w: &mut Widgets, control: &Control, key: Key) -> bool {
    match control {
        Control::Slider {
            name,
            value,
            min,
            max,
            step,
        } => {
            let to = match key {
                Key::Right => value + step,
                Key::Left => value - step,
                Key::PageUp => value + step * 10.0,
                Key::PageDown => value - step * 10.0,
                Key::Home => *min,
                Key::End => *max,
                Key::Enter | Key::Space | Key::Backspace | Key::Text(_) => return false,
            };
            let to = stepped(to.clamp(*min, *max), *step);
            let moved = (to - value).abs() > f64::EPSILON;
            if moved {
                w.reply.set(name, Value::Number(to));
            }
            moved
        }
        Control::Field {
            name,
            text,
            number,
            lines,
        } => {
            let mut next = text.clone();
            match key {
                Key::Text(c) => next.push(c),
                Key::Space => next.push(' '),
                Key::Backspace => {
                    next.pop();
                }
                Key::Enter if *lines => next.push('\n'),
                Key::Enter
                | Key::Left
                | Key::Right
                | Key::PageUp
                | Key::PageDown
                | Key::Home
                | Key::End => return false,
            }
            w.reply.set(name, typed(*number, next));
            true
        }
        Control::Pick { name, to } if pressing(key) => {
            w.reply.set(name, to.clone());
            true
        }
        Control::Press(Some(action)) if pressing(key) => {
            w.run(action);
            true
        }
        Control::Submit { form, action } if pressing(key) && !w.sent.contains(form) => {
            w.sent.push(*form);
            if let Some(action) = action {
                w.run(action);
            }
            true
        }
        Control::Pick { .. } | Control::Press(_) | Control::Submit { .. } => false,
    }
}

/// A number kept to the step's decimals: 0.1 + 0.2 is 0.3 on a slider.
fn stepped(value: f64, step: f64) -> f64 {
    let written = step.to_string();
    let places = written
        .split_once('.')
        .map_or(0, |(_, part)| part.len())
        .min(10);
    format!("{value:.places$}").parse().unwrap_or(value)
}

/// What a field holds once typed into: a number stays a number while it reads as one.
fn typed(number: bool, text: String) -> Value {
    let read = Value::Text(text.clone()).number();
    if number && !text.trim().is_empty() && read.is_finite() {
        Value::Number(read)
    } else {
        Value::Text(text)
    }
}

pub(super) fn slider(w: &mut Widgets, node: Node<'_>, width: usize) -> Rows {
    let name = draw::bound(w, node);
    let min = draw::number(w, node, "min", 0.0);
    // A max below the min leaves the slider the one place, its min.
    let max = draw::number(w, node, "max", 100.0).max(min);
    let step = draw::number(w, node, "step", 1.0);
    let held = name.as_deref().map_or(Value::Null, |n| w.named(n)).number();
    let value = if held.is_finite() { held } else { min }.clamp(min, max);
    let focused = name.is_some_and(|name| {
        w.control(Control::Slider {
            name,
            value,
            min,
            max,
            step,
        })
    });
    let unit = draw::shown(w, node, "unit").map_or_else(String::new, |u| format!(" {u}"));
    let figure = format!("{}{unit}", Value::Number(value).shown());
    let head = draw::shown(w, node, "label").unwrap_or_default();
    let gap = width
        .saturating_sub(crate::wrap::width(&head) + crate::wrap::width(&figure))
        .max(1);
    let room = width.max(4);
    let span = (max - min).max(f64::MIN_POSITIVE);
    let at = draw::cells((value - min) / span * draw::count(room - 1));
    let knob = if focused {
        focus().add_modifier(Modifier::BOLD)
    } else {
        style::bold()
    };
    vec![
        Line::from(vec![
            Span::styled(head, if focused { focus() } else { Style::new() }),
            air(gap),
            Span::styled(figure, style::bold()),
        ]),
        Line::from(vec![
            Span::raw("━".repeat(at)),
            Span::styled("●", knob),
            Span::styled("─".repeat(room.saturating_sub(at + 1)), style::dim()),
        ]),
    ]
}

/// The row of `rows`, `text` wrapped to `room`, where the next letter goes: the last, with the
/// spaces typed at its end, which a wrap leaves out; or one more, where that row is full.
fn typed_to(rows: &mut Rows, text: &str, room: usize) -> usize {
    let spaces = text.len() - text.trim_end_matches(' ').len();
    match rows.last_mut() {
        Some(last) if line_width(last) + spaces < room => last.spans.push(air(spaces)),
        Some(_) | None => rows.push(Line::default()),
    }
    rows.len() - 1
}

/// A field: a prompt and what is typed after it, as a terminal asks; the hint is dim.
pub(super) fn field(w: &mut Widgets, node: Node<'_>, width: usize, lines: bool) -> Rows {
    let name = draw::bound(w, node);
    let held = name.as_deref().map_or(Value::Null, |n| w.named(n));
    let number = matches!(held, Value::Number(_));
    let text = if matches!(held, Value::Null) {
        String::new()
    } else {
        held.shown()
    };
    let focused = name.is_some_and(|name| {
        w.control(Control::Field {
            name,
            text: text.clone(),
            number,
            lines,
        })
    });
    let hint = draw::shown(w, node, "placeholder").filter(|_| text.is_empty());
    let look = if hint.is_some() {
        style::dim().add_modifier(Modifier::ITALIC)
    } else {
        Style::new()
    };
    let parts: Vec<String> = hint.map_or_else(
        || text.split('\n').map(str::to_owned).collect(),
        |h| vec![h],
    );
    let room = width.saturating_sub(2).max(1);
    let mut rows: Rows = vec![];
    for part in &parts {
        let line = Line::from(Span::styled(part.clone(), look));
        rows.extend(wrap(&line, room, &Line::default(), &Line::default()));
    }
    let cursor_row = match text.is_empty() {
        true => 0,
        false if focused => typed_to(&mut rows, &text, room),
        false => rows.len(),
    };
    let tall = if lines {
        draw::cells(draw::number(w, node, "rows", 2.0).clamp(1.0, 8.0))
    } else {
        1
    };
    while rows.len() < tall {
        rows.push(Line::default());
    }
    let mut out: Rows = draw::shown(w, node, "label")
        .map(|label| Line::from(Span::styled(label, style::dim())))
        .into_iter()
        .collect();
    for (index, row) in rows.into_iter().enumerate() {
        let prompt = match (index, focused) {
            (0, true) => Span::styled("› ", focus().add_modifier(Modifier::BOLD)),
            (0, false) => Span::styled("› ", style::dim()),
            _ => air(2),
        };
        let cursor = (focused && index == cursor_row)
            .then(|| Span::styled(" ", Style::new().add_modifier(Modifier::REVERSED)));
        let mut spans = vec![prompt];
        if text.is_empty() {
            spans.extend(cursor);
            spans.extend(row.spans);
        } else {
            spans.extend(row.spans);
            spans.extend(cursor);
        }
        out.push(Line::from(spans));
    }
    out
}

/// The kinds of choice drawn as one row: the mark, then the words.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Radio,
    Checkbox,
    Switch,
}

pub(super) fn choice(w: &mut Widgets, node: Node<'_>, width: usize, kind: Choice) -> Rows {
    let own = draw::attr(w, node, "value");
    let name = match kind {
        Choice::Radio => w.at.groups.last().cloned().flatten(),
        Choice::Checkbox | Choice::Switch => draw::bound(w, node),
    };
    let current = name.as_deref().map_or(Value::Null, |n| w.named(n));
    let own_value = own.clone().unwrap_or(Value::Null);
    let listed = current.as_list().unwrap_or_default().to_vec();
    let (on, to) = match (kind, &own) {
        (Choice::Radio, _) => (current.json() == own_value.json(), own_value),
        (Choice::Checkbox, Some(own)) => {
            let has = listed.iter().any(|item| item.json() == own.json());
            let next = if has {
                listed
                    .iter()
                    .filter(|item| item.json() != own.json())
                    .cloned()
                    .collect()
            } else {
                [listed, vec![own.clone()]].concat()
            };
            (has, Value::list(next))
        }
        (Choice::Checkbox | Choice::Switch, None) | (Choice::Switch, Some(_)) => {
            (current.truthy(), Value::Bool(!current.truthy()))
        }
    };
    let focused = name.is_some_and(|name| w.control(Control::Pick { name, to }));
    let sign = match (kind, on) {
        (Choice::Radio, true) => "(•)",
        (Choice::Radio, false) => "( )",
        (Choice::Checkbox | Choice::Switch, true) => "[✓]",
        (Choice::Checkbox | Choice::Switch, false) => "[ ]",
    };
    let label = draw::shown(w, node, "label").filter(|_| kind == Choice::Switch);
    let words = match label {
        Some(label) => Line::from(label),
        None => parts::line(w, node, width.saturating_sub(4)),
    };
    let mark = match (focused, on) {
        (true, _) => focus(),
        (false, true) => style::bold(),
        (false, false) => style::dim(),
    };
    let mut spans = vec![Span::styled(sign, mark), air(1)];
    spans.extend(words.spans.into_iter().map(|span| {
        let style = if focused {
            span.style.patch(focus())
        } else {
            span.style
        };
        span.style(style)
    }));
    vec![Line::from(spans)]
}
