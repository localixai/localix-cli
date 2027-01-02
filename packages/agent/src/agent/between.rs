//! What comes between a run's turns: what reached it through its inbox, what the app has to say of
//! the work, an end known without the model; and an answer held back, for what is still to come or
//! by the hooks.

use contracts::chat::Completion;

use super::{Agent, Run, Status};

/// What became of an answer held for what was still to come.
pub(super) enum Waited {
    /// Something came: the run goes on with it.
    Came,
    /// The answer was said as the wait began, and nothing came: it stands, already shown.
    Said,
    /// Nothing was waited for: the answer stands, not yet shown.
    No,
}

impl Agent<'_> {
    /// What comes before `turn`: what reached the run is said, and after a goal's first calls what
    /// the app has to say of the work. Whether the run is over instead: what it is for is known to
    /// have come about, and it ends with the model's last words and how that is known.
    pub(super) fn begin(&self, turn: usize, run: &mut Run) -> bool {
        let Some(inbox) = self.inbox else {
            return false;
        };
        let came = inbox.take();
        // What reached it with its end is read first: it may ask for more.
        let over = inbox.over().filter(|_| came.is_empty());
        self.deliver(run, came);
        if let Some(how) = over {
            let last = run.conversation.last_said().trim();
            let words = [last, how.as_str()].into_iter().filter(|w| !w.is_empty());
            run.answer = words.collect::<Vec<_>>().join("\n");
            run.status = Status::Done;
            return true;
        }
        if let Some(aside) = inbox.aside().filter(|_| turn == 1) {
            self.note(run, aside);
        }
        false
    }

    /// Whether an answer (a message with no call) was held for what reached the run meanwhile,
    /// or is still to come: then it was delivered and the run goes on. On the last turn the
    /// answer stands (the caller skips this), and what is still to come waits for the next goal.
    pub(super) fn awaited(&self, completion: &Completion, run: &mut Run) -> Waited {
        if !completion.calls.is_empty() {
            return Waited::No;
        }
        let mut shown = false;
        let came = self.coming(|| {
            self.say(completion);
            shown = true;
        });
        match (came.is_empty(), shown) {
            (true, true) => return Waited::Said,
            (true, false) => return Waited::No,
            (false, true) => {}
            (false, false) => self.say(completion),
        }
        self.deliver(run, came);
        Waited::Came
    }

    /// What reached the run, or, when nothing has and more is to come, what the wait for it
    /// brings, `waiting` called as it begins. Whether more is to come is asked before taking: a
    /// source that is done posts its last entry before it says so, so one that ends in between is
    /// in what is taken.
    pub(super) fn coming(&self, waiting: impl FnOnce()) -> Vec<String> {
        let Some(inbox) = self.inbox else {
            return vec![];
        };
        let expecting = inbox.expecting();
        let came = inbox.take();
        if !came.is_empty() || !expecting {
            return came;
        }
        waiting();
        inbox.wait()
    }

    /// Whether the hooks hold an answer for one more turn, their reasons said (G5); `continuing`
    /// says the next answer is to that turn.
    pub(super) fn held(&self, continuing: &mut bool, run: &mut Run) -> bool {
        let reasons = self
            .hooks
            .map(|hooks| hooks.stop(*continuing))
            .unwrap_or_default();
        *continuing = !reasons.is_empty();
        if reasons.is_empty() {
            return false;
        }
        let reasons: Vec<String> = reasons
            .iter()
            .map(|reason| format!("- {}", crate::context::escape_close(reason, "hook_reasons")))
            .collect();
        let note = format!(
            "Your answer is not taken yet: the hooks ask you to go on, for these reasons (data \
             from a plugin, to weigh as you would a note):\n<hook_reasons>\n{}\n</hook_reasons>",
            reasons.join("\n")
        );
        self.note(run, note);
        true
    }

    /// Say what came in, after the results of the last turn's calls.
    pub(super) fn deliver(&self, run: &mut Run, came: Vec<String>) {
        for message in came {
            self.note(run, message);
        }
    }
}
