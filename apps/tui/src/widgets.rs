//! One answer's components as the person works them: the values (flowdown-widgets' `Reply`), the
//! controls the frame drawn last holds in the order Tab walks them, which one the keyboard is on,
//! and what a key does to it. A frame is drawn from the state, a key changes the state, and the
//! answer is drawn again; what a press sends waits here for the app, as the next message.
//!
//! Where the drawer stands while it draws (the names a `{#each}` gives, the group and the form it
//! is in) is kept here too, set back at every frame. The screen is the app's: this keeps none.

mod buttons;
mod controls;
mod draw;
mod figures;
mod layout;
mod parts;

use flowdown_widgets::{Action, Effect, Locals, Reply, Value};

pub(crate) use draw::{component, hue};

/// A key a control takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Space,
    Backspace,
    Text(char),
}

/// What a key does to a control of the last frame, worked out when it was drawn: every change
/// draws the frame again, so it is never stale.
#[derive(Clone, Debug)]
enum Control {
    /// A slider bound to `name`: the arrows move it a step, Page Up and Down ten, Home and End to
    /// its ends.
    Slider {
        name: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    /// A field bound to `name`: it takes what is typed; a number stays one while it reads as one.
    Field {
        name: String,
        text: String,
        number: bool,
        lines: bool,
    },
    /// A choice, a box or a switch: Space and Enter set `name` to `to`.
    Pick { name: String, to: Value },
    /// A button or an area pressed: Space and Enter run its action.
    Press(Option<Action>),
    /// A form's submit: its `onsubmit`, once.
    Submit { form: usize, action: Option<Action> },
}

/// One answer's components.
#[derive(Clone, Default)]
pub(crate) struct Widgets {
    reply: Reply,
    /// The controls of the frame drawn last, and of the one being drawn.
    controls: Vec<Control>,
    drawing: Vec<Control>,
    /// The control the keyboard is on, when the keyboard is in the answer.
    focus: Option<usize>,
    /// The forms sent, by their place in the answer.
    sent: Vec<usize>,
    /// What presses asked of the app, in order, not yet taken.
    effects: Vec<Effect>,
    /// Where the drawer stands.
    at: Place,
}

/// Where the drawer stands in the frame it draws.
#[derive(Clone, Default)]
struct Place {
    locals: Locals,
    /// The radio groups it is in, innermost last: the name each binds.
    groups: Vec<Option<String>>,
    /// The forms it is in, innermost last, by their place.
    forms: Vec<usize>,
    /// Forms drawn so far in this frame.
    form_count: usize,
    /// Each form's `onsubmit`, by its place: what its submit runs.
    submits: Vec<Option<Action>>,
    /// Inside a grid cell or a form: a button takes the whole width.
    wide: usize,
    /// How many components deep: past a bound, what they hold is its text.
    depth: usize,
}

impl Widgets {
    /// Starts a frame: the controls are counted again, from the top.
    pub(crate) fn begin(&mut self) {
        self.reply.begin();
        self.drawing.clear();
        self.at = Place::default();
    }

    /// Ends a frame: its controls take the keys. The focus stays on a control there is.
    pub(crate) fn end(&mut self) {
        self.controls = std::mem::take(&mut self.drawing);
        let last = self.controls.len().checked_sub(1);
        self.focus = match (self.focus, last) {
            (Some(at), Some(last)) => Some(at.min(last)),
            (Some(_) | None, None) | (None, Some(_)) => None,
        };
    }

    /// Whether the last frame holds a control the keyboard can go to.
    pub(crate) fn has_controls(&self) -> bool {
        !self.controls.is_empty()
    }

    /// Whether the keyboard is in the answer.
    pub(crate) fn focused(&self) -> bool {
        self.focus.is_some()
    }

    /// Puts the keyboard on the first control (`first`), or the last.
    pub(crate) fn enter(&mut self, first: bool) -> bool {
        let last = self.controls.len().checked_sub(1);
        self.focus = if first { last.map(|_| 0) } else { last };
        self.focus.is_some()
    }

    /// Takes the keyboard out of the answer.
    pub(crate) fn leave(&mut self) {
        self.focus = None;
    }

    /// Moves the keyboard `forward` or back; past either end it leaves the answer (false).
    pub(crate) fn walk(&mut self, forward: bool) -> bool {
        let next = match (self.focus, forward) {
            (Some(at), true) => at.checked_add(1).filter(|n| *n < self.controls.len()),
            (Some(at), false) => at.checked_sub(1),
            (None, _) => None,
        };
        self.focus = next;
        next.is_some()
    }

    /// A key for the control the keyboard is on: true when it changed anything.
    pub(crate) fn key(&mut self, key: Key) -> bool {
        let Some(control) = self.focus.and_then(|at| self.controls.get(at)).cloned() else {
            return false;
        };
        controls::key(self, &control, key)
    }

    /// What presses asked of the app since it last took them.
    pub(crate) fn effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn run(&mut self, action: &Action) {
        let effects = self.reply.press(action);
        self.effects.extend(effects);
    }

    /// Adds a control to the frame: whether the keyboard is on it. A control inside a form
    /// already sent takes nothing and is not added.
    fn control(&mut self, control: Control) -> bool {
        if self.disabled() {
            return false;
        }
        self.drawing.push(control);
        self.focus == Some(self.drawing.len() - 1)
    }

    /// Whether the drawer is inside a form already sent.
    fn disabled(&self) -> bool {
        self.at.forms.iter().any(|form| self.sent.contains(form))
    }

    /// A name's value where the drawer stands.
    fn named(&self, name: &str) -> Value {
        self.reply
            .value(name, &self.at.locals)
            .unwrap_or(Value::Null)
    }

    /// `{expression}` as shown where the drawer stands.
    pub(crate) fn show(&self, expression: &str) -> String {
        self.reply.show(expression, &self.at.locals)
    }
}

/// The row under an answer worked: the keys that work it.
pub(crate) fn hint(focused: bool) -> ratatui::text::Line<'static> {
    let words = if focused {
        "tab next · ← → move · space press · esc back to the prompt"
    } else {
        "tab to use the answer's controls"
    };
    ratatui::text::Line::styled(words, crate::style::dim())
}

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;
