//! What is pressed: a button, `[ words ]`, the whole width in a grid cell or a form and one plate
//! under focus; an area pressed as a whole, framed, its frame in the accent under focus. A form's
//! submit runs its `onsubmit` once, and the form is drawn as answered.

use flowdown::Node;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::controls::focus;
use super::layout::{Rows, air, centred, framed};
use super::{Control, Widgets, draw, parts};
use crate::style;
use crate::wrap::line_width;

/// A button: `[ words ]`, the whole width in a grid cell or a form; one plate under focus.
pub(super) fn button(w: &mut Widgets, node: Node<'_>, width: usize) -> Rows {
    let submit = draw::attr(w, node, "submit").is_some_and(|v| v.truthy());
    let around = w.at.forms.last().copied();
    let sent = around.is_some_and(|form| w.sent.contains(&form));
    let control = match (submit, around) {
        (true, Some(form)) => Control::Submit {
            form,
            action: w.at.submits.get(form).cloned().flatten(),
        },
        (true, None) => Control::Press(None),
        (false, _) => Control::Press(w.reply.action(node, "onpress", &w.at.locals)),
    };
    let focused = w.control(control);
    let solid = draw::shown(w, node, "variant").as_deref() == Some("solid");
    let hue = draw::shown(w, node, "color")
        .and_then(|name| draw::hue(&name))
        .or_else(|| solid.then(style::bold));
    let words = parts::line(w, node, width.saturating_sub(4));
    let mut label = vec![air(1)];
    label.extend(words.spans.into_iter().map(|span| {
        let style = span.style.add_modifier(Modifier::BOLD);
        let style = match (focused, hue) {
            (false, Some(hue)) => style.patch(hue),
            (true, _) | (false, None) => style,
        };
        span.style(style)
    }));
    label.push(air(1));
    let label = Line::from(label);
    let wide = w.at.wide > 0;
    let middle = if wide {
        centred(
            label.clone(),
            line_width(&label).max(width.saturating_sub(2)),
        )
    } else {
        label
    };
    let edge = match (solid, hue) {
        (true, Some(hue)) => hue,
        (true, None) | (false, _) => style::dim(),
    };
    let (edge, plate) = if focused {
        (focus(), Some(Style::new().add_modifier(Modifier::REVERSED)))
    } else {
        (edge, (sent && submit).then(style::dim))
    };
    let mut spans = vec![Span::styled("[", edge)];
    spans.extend(middle.spans.into_iter().map(|span| match plate {
        Some(plate) => {
            let style = plate.add_modifier(span.style.add_modifier & Modifier::BOLD);
            span.style(style)
        }
        None => span,
    }));
    spans.push(Span::styled("]", edge));
    vec![Line::from(spans)]
}

/// An area pressed as a whole: what it holds centred in a frame, in the accent under focus.
pub(super) fn pressable(w: &mut Widgets, node: Node<'_>, width: usize) -> Rows {
    let action = w.reply.action(node, "onpress", &w.at.locals);
    let focused = w.control(Control::Press(action));
    let mut rows = vec![Line::default()];
    rows.extend(parts::stacked(w, node, width.saturating_sub(4)));
    rows.push(Line::default());
    let edge = if focused { focus() } else { style::dim() };
    framed(rows, width, edge, true)
}
