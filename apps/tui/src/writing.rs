//! A session's answer as the model writes it (`Event::Writing`), into its view's [`Answer`]: drawn
//! at the frame in the live area when the session is shown, its final blocks printed as they
//! settle, and ended by the `Answer` that says its words whole, which then prints only what is
//! left of it. Anything else the session shows first (a call, a note, the task's end, another
//! reply) leaves its words as they were shown, and the `Answer` naming them is not shown twice.

use std::time::Instant;

use protocol::{Event, Writing};
use ratatui::text::Line;

use super::answer::{Answer, Worked};
use super::app::App;
use super::cells;
use super::screen::Block;

/// Said where words already printed were void: the scrollback keeps them, and the reply comes
/// again under this.
const AGAIN: &str = "The reply was cut off and asked again: it comes again below.";

impl App {
    /// The answer of the session at `at` as the model writes it.
    pub(super) fn writing(&mut self, at: usize, writing: Writing) {
        let width = self.width;
        let shown = self.views.sessions[at].id == self.views.shown;
        match writing {
            Writing::More(text) => {
                self.freeze(at);
                // Another reply's words: the last one's stand as they were shown.
                if self.views.sessions[at]
                    .writing
                    .as_ref()
                    .is_some_and(Answer::is_over)
                {
                    self.close_writing(at);
                }
                let view = &mut self.views.sessions[at];
                view.spoken = None;
                view.writing.get_or_insert_with(Answer::default).more(&text);
            }
            Writing::Again => {
                let answer = self.views.sessions[at].writing.as_mut();
                if answer.is_some_and(Answer::again) && shown {
                    let note = Block::text(width, AGAIN.into(), cells::note);
                    self.pending.push(note);
                }
            }
            Writing::Over => {
                if let Some(answer) = &mut self.views.sessions[at].writing {
                    answer.over();
                }
            }
        }
    }

    /// `text`, said whole by the session at `at`: the end of the answer being written, printed
    /// past what was printed of it; nothing when it was already shown as written; else its block.
    pub(super) fn said_whole(&mut self, at: usize, text: String) -> Option<Block> {
        let view = &mut self.views.sessions[at];
        if let Some(answer) = view.writing.take() {
            self.ended(at, answer, text);
            return None;
        }
        match view.spoken.take() {
            Some(spoken) if spoken.trim() == text.trim() => None,
            Some(_) | None => match Worked::of(&text, 0, self.width) {
                Some(worked) => {
                    self.freeze(at);
                    self.views.sessions[at].working = Some(worked);
                    None
                }
                None => Some(Block::text(self.width, text, cells::agent)),
            },
        }
    }

    /// The answer being written in the session at `at` ends as it was shown, its words kept so
    /// that an `Answer` naming them is not shown again.
    pub(super) fn close_writing(&mut self, at: usize) {
        let Some(answer) = self.views.sessions[at].writing.take() else {
            return;
        };
        let text = answer.text().to_string();
        self.views.sessions[at].spoken = Some(text.clone());
        if !text.trim().is_empty() {
            self.ended(at, answer, text);
        }
    }

    /// `answer` ended as `said`: the transcript keeps it whole, the screen prints what is left.
    fn ended(&mut self, at: usize, answer: Answer, said: String) {
        // An answer with controls stays to be worked, in the live area, until the next message.
        if let Some(worked) = Worked::of(&said, answer.printed(), self.width) {
            self.freeze(at);
            self.views.sessions[at].working = Some(worked);
            return;
        }
        let (whole, rest) = answer.end(said, self.width);
        let view = &mut self.views.sessions[at];
        if view.id == self.views.shown {
            self.pending.extend(rest);
        }
        view.blocks.push(whole);
    }

    /// The frame's turn for the answer the session shown is writing: its final blocks printed.
    pub(crate) fn write_frame(&mut self, now: Instant) {
        let (width, at) = (self.width, self.views.shown_at());
        let beat = self.views.sessions[at].busy;
        let piece = (self.views.sessions[at].writing.as_mut())
            .and_then(|answer| answer.frame(width, now, beat));
        self.pending.extend(piece);
        let worked = self.views.sessions[at].working.as_mut();
        self.pending
            .extend(worked.and_then(|worked| worked.frame(width)));
    }

    /// The answer worked in the session at `at` is left as it is when `event` begins another
    /// task or ends the session.
    pub(super) fn freeze_for(&mut self, at: usize, event: &Event) {
        if matches!(
            event,
            Event::TaskStarted(_) | Event::Earlier(_) | Event::LaneEnded
        ) {
            self.freeze(at);
        }
    }

    /// The answer being worked in the session at `at` stops being worked: printed as it was
    /// left, then what came after it.
    pub(super) fn freeze(&mut self, at: usize) {
        let Some(worked) = self.views.sessions[at].working.take() else {
            return;
        };
        let (whole, rest, after) = worked.freeze(self.width);
        let view = &mut self.views.sessions[at];
        if view.id == self.views.shown {
            self.pending.extend(rest);
        }
        view.blocks.push(whole);
        for block in after {
            self.push(at, block);
        }
    }

    /// The rows the live area draws of the answer the session shown is writing, a blank row
    /// under them.
    pub(super) fn writing_rows(&self) -> Vec<Line<'static>> {
        let live = self.shown().writing.as_ref().map_or(&[][..], Answer::live);
        let mut rows = live.to_vec();
        if let Some(worked) = &self.shown().working {
            rows.extend(worked.live().iter().cloned());
            rows.push(Line::default());
            rows.push(super::widgets::hint(worked.has_focus()));
        }
        if !rows.is_empty() {
            rows.push(Line::default());
        }
        rows
    }
}

/// Whether `event` ends the answer being written as it was shown: what it adds to the
/// transcript, or a call, comes after the words.
pub(super) fn closes(event: &Event) -> bool {
    match event {
        Event::Header(_)
        | Event::Note(_)
        | Event::Error(_)
        | Event::TaskStarted(_)
        | Event::Call { .. }
        | Event::Result { .. }
        | Event::TaskEnded { .. }
        | Event::Earlier(_)
        | Event::Steered(_)
        | Event::Closed
        | Event::AgentsCleared
        | Event::LaneEnded => true,
        Event::Writing(_)
        | Event::Answer(_)
        | Event::Mode(_)
        | Event::Step(_)
        | Event::Updated(_)
        | Event::LaneStarted { .. }
        | Event::Saved(_)
        | Event::Show(_)
        | Event::Started { .. }
        | Event::Spent(_)
        | Event::Total(_)
        | Event::Prefill(_)
        | Event::Context(_)
        | Event::Jobs(_)
        | Event::JobOutput { .. }
        | Event::Queue { .. }
        | Event::Copy(_)
        | Event::Quit => false,
    }
}

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;
