//! The keys while the person works the controls of the last answer (`answer/worked.rs`). Tab
//! from an empty prompt goes into the answer, onto its first control; Tab and Shift+Tab walk the
//! controls and, past the last or the first, give the keys back to the prompt, as Esc does. The
//! arrows move a slider, else walk; Space and Enter press, tick and choose; a field takes what is
//! typed. What a press sends is said as the person's next message.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use flowdown_widgets::Effect;

use super::app::{Action, App};
use super::widgets::Key;

impl App {
    /// Whether Tab goes into the answer shown: it ended with controls, nothing runs, nothing is
    /// typed and nothing offered.
    pub(super) fn enters_worked(&self) -> bool {
        self.shown().working.is_some() && self.busy().is_none() && self.composer.is_empty()
    }

    /// The keyboard goes into the answer shown, onto its first control.
    pub(super) fn enter_worked(&mut self) {
        let at = self.views.shown_at();
        if let Some(worked) = &mut self.views.sessions[at].working {
            worked.widgets().enter(true);
        }
    }

    /// Whether the keyboard is in the answer shown.
    pub(crate) fn in_worked(&self) -> bool {
        self.shown()
            .working
            .as_ref()
            .is_some_and(|worked| worked.has_focus())
    }

    /// A key while the keyboard is in the answer shown.
    pub(super) fn worked_key(&mut self, key: KeyEvent) -> Option<Action> {
        let at = self.views.shown_at();
        let Some(worked) = &mut self.views.sessions[at].working else {
            return None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let code = key.code;
        if code == KeyCode::Esc {
            worked.widgets().leave();
        } else if ctrl && matches!(code, KeyCode::Char(_)) {
            worked.widgets().leave();
            return self.key(key, std::time::Instant::now());
        } else if matches!(code, KeyCode::Tab | KeyCode::Down) {
            worked.widgets().walk(true);
        } else if matches!(code, KeyCode::BackTab | KeyCode::Up) {
            worked.widgets().walk(false);
        } else if matches!(code, KeyCode::Left | KeyCode::Right) {
            // An arrow a slider does not take moves the keyboard that way.
            let right = code == KeyCode::Right;
            if !worked.key(if right { Key::Right } else { Key::Left }) {
                worked.widgets().walk(right);
            }
        } else if let Some(key) = control_key(code) {
            worked.key(key);
        }
        let effects = worked.widgets().effects();
        for effect in effects {
            match effect {
                // What the answer sends is the person's next message, as if typed.
                Effect::Send { text, data } => self.tell(said(text, data.as_ref()), vec![], false),
                // An action of a host's own: this one has none.
                Effect::App { .. } => {}
            }
        }
        None
    }
}

/// What a press sends, as the person's message: its words, and the data it carries (the values
/// the answer computed) on the line after them as JSON, so the model reads what was chosen.
fn said(text: String, data: Option<&flowdown_widgets::Value>) -> String {
    match data {
        Some(data) => format!("{text}\n{}", data.json()),
        None => text,
    }
}

/// The key a control takes for `code`, if any.
fn control_key(code: KeyCode) -> Option<Key> {
    let named = [
        (KeyCode::PageUp, Key::PageUp),
        (KeyCode::PageDown, Key::PageDown),
        (KeyCode::Home, Key::Home),
        (KeyCode::End, Key::End),
        (KeyCode::Enter, Key::Enter),
        (KeyCode::Backspace, Key::Backspace),
        (KeyCode::Char(' '), Key::Space),
    ];
    if let Some((_, key)) = named.into_iter().find(|(c, _)| *c == code) {
        return Some(key);
    }
    if let KeyCode::Char(c) = code {
        return Some(Key::Text(c));
    }
    None
}

#[cfg(test)]
#[path = "working_tests.rs"]
mod tests;
