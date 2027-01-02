//! The session's side of the seam: what it reports, and how it asks and waits. Each report is a
//! frame to the interface, in the session's name; each question goes out with an id and waits
//! for the reply under it (W5); a stopped task withdraws it, and so does the person leaving or
//! the lane closing. Entries come from the server's own queue ([`Inputs`]), never from the
//! interface's state.

mod picker;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use protocol::{Approval, Asked, Event, Reply, ToClient};

use super::inputs::{Inputs, Typed};
use super::work::Work;
use crate::sync::{Bell, lock};

/// How often a waiting question looks at its stop on its own: a stop by id rings [`ring`], but a
/// stop of the whole process (SIGTERM, the window closed) cannot, from a signal handler.
const STOP_FALLBACK: Duration = Duration::from_secs(1);

/// How often a line asked until something else comes (a sign-in's browser) looks at it: that
/// something rings nothing, and the person is waiting on it.
pub(super) const DONE_POLL: Duration = Duration::from_millis(100);

/// Rung whenever a waiting question may be over: a reply, a withdrawal, a stop.
static BELL: Bell = Bell::new();

/// Wake every question waiting, to look again at its reply and its stop.
pub(crate) fn ring() {
    BELL.ring();
}

/// A question waiting: the session it is in, and where its reply goes.
type Waiting = (Option<Arc<str>>, SyncSender<Reply>);

/// Waiting questions and which sessions have closed, under one lock so a question asked just
/// after `left` or `abandon` never blocks forever (R7).
#[derive(Default)]
struct AskedTable {
    waiting: HashMap<u64, Waiting>,
    left: bool,
    abandoned: HashSet<String>,
}

/// What the server holds of its interface: where its frames go, the questions waiting for a
/// reply, and every lane's entries.
pub(crate) struct Peer {
    /// The interface's channel: a send never blocks (W6), and one to an interface that is gone
    /// is let go, as nobody is there to read it.
    out: Arc<dyn Fn(ToClient) + Send + Sync>,
    idle_work: bool,
    asked: Mutex<AskedTable>,
    next: AtomicU64,
    pub(crate) inputs: Inputs,
    /// What runs in the lanes, for the question asked before quitting.
    pub(crate) work: Work,
    /// Optional channel to the desk for opening new lanes (e.g. `/fork`), cleared in [`Self::left`]
    /// so closing the interface drops the last sender and wakes the desk's shutdown immediately.
    desk: Mutex<Option<Sender<crate::desk::Request>>>,
}

impl Peer {
    /// A peer whose frames go to `out`, the interface's channel.
    pub(crate) fn new(out: Sender<ToClient>) -> Arc<Self> {
        Self::delivering(true, move |frame| {
            let _ = out.send(frame);
        })
    }

    /// Deliver frames to a nonblocking adapter that runs only client-submitted tasks.
    pub(crate) fn stream(deliver: impl Fn(ToClient) + Send + Sync + 'static) -> Arc<Self> {
        Self::delivering(false, deliver)
    }

    fn delivering(
        idle_work: bool,
        deliver: impl Fn(ToClient) + Send + Sync + 'static,
    ) -> Arc<Self> {
        let out = Arc::new(deliver);
        let told = Arc::clone(&out);
        let inputs = Inputs::new(move |lane, event| {
            let session = Some(lane.to_string());
            told(ToClient::Event { session, event });
        });
        Arc::new(Self {
            out,
            idle_work,
            asked: Mutex::default(),
            next: AtomicU64::new(1),
            inputs,
            work: Work::default(),
            desk: Mutex::default(),
        })
    }

    /// Attach the desk request sender so server commands like `/fork` can open a new lane.
    pub(crate) fn set_desk(&self, desk: Sender<crate::desk::Request>) {
        *lock(&self.desk) = Some(desk);
    }

    /// The person's reply to question `id`, and the interface told it no longer waits (W5); a
    /// reply to a question that does not wait (withdrawn, or answered already) is let go.
    pub(crate) fn replied(&self, id: u64, reply: Reply) {
        let waiting = self.asked().waiting.remove(&id);
        if let Some((_, waiting)) = waiting {
            let _ = waiting.send(reply);
            self.send(ToClient::Resolved { id });
            ring();
        }
    }

    /// The person left (said so, or the interface is gone): every prompt ends with nothing, and
    /// every question waiting with it.
    pub(crate) fn left(&self) {
        *lock(&self.desk) = None;
        self.inputs.leave();
        self.abandon(None);
    }

    /// Nobody will answer what session `lane` (every session, for `None`) waits for: the person
    /// left, or the lane was closed. Its questions end with nothing; each thread that asked one
    /// tells the interface, after its question (R7: told here, it could come first).
    pub(crate) fn abandon(&self, lane: Option<&str>) {
        let mut table = self.asked();
        match lane {
            None => table.left = true,
            Some(id) => {
                table.abandoned.insert(id.to_string());
            }
        }
        table
            .waiting
            .retain(|_, (session, _)| lane.is_some_and(|lane| session.as_deref() != Some(lane)));
        drop(table);
        ring();
    }

    /// Clear `lane` from the abandoned set when that session is opened again so future approvals
    /// and pickers work normally.
    pub(crate) fn reopen(&self, lane: &str) {
        self.asked().abandoned.remove(lane);
    }

    /// Withdraw a single question `id` without abandoning its session (e.g. a cancelled turn).
    pub(crate) fn decline(&self, id: u64) {
        if self.asked().waiting.remove(&id).is_some() {
            ring();
        }
    }

    /// `frame` to the interface; nothing when it is gone.
    pub(crate) fn send(&self, frame: ToClient) {
        (self.out)(frame);
    }

    fn asked(&self) -> MutexGuard<'_, AskedTable> {
        lock(&self.asked)
    }
}

/// The session's side of the interface: cheap to clone, one per thing that reports or asks.
#[derive(Clone)]
pub(crate) struct Ui {
    peer: Arc<Peer>,
    /// The session whose reports these are; `None` for the server's own.
    lane: Option<Arc<str>>,
}

impl Ui {
    pub(crate) fn new(peer: Arc<Peer>) -> Self {
        Self { peer, lane: None }
    }

    /// Whether jobs may open a new task while nobody is submitting one.
    pub(crate) fn opens_idle_work(&self) -> bool {
        self.peer.idle_work
    }

    /// Ask the desk to open a newly forked session `id` inheriting `mode` from its live parent;
    /// returns `true` if a desk is attached. Clones the sender and releases the mutex before
    /// sending (R6, P2-09).
    pub(crate) fn open_fork(&self, id: String, mode: String) -> bool {
        let desk = lock(&self.peer.desk).clone();
        desk.is_some_and(|desk| {
            desk.send(crate::desk::Request::OpenFork { id, mode })
                .is_ok()
        })
    }

    /// The same interface, for what session `id` (a lane or an agent) sends.
    pub(crate) fn for_lane(&self, id: &str) -> Self {
        Self {
            peer: Arc::clone(&self.peer),
            lane: Some(id.into()),
        }
    }

    fn session(&self) -> &str {
        self.lane.as_deref().unwrap_or_default()
    }

    /// Report `event`, in the session's name; what runs in the lanes learns of it, after a lane
    /// that starts is given its queue (what is typed for a lane known open is kept).
    pub(crate) fn send(&self, event: Event) {
        if let Event::LaneStarted { id, .. } = &event {
            self.peer.reopen(id);
            self.peer.inputs.open(id);
        }
        self.peer.work.saw(self.lane.as_deref(), &event);
        let session = self.lane.as_deref().map(str::to_string);
        self.peer.send(ToClient::Event { session, event });
    }

    /// The person's next entry; `None` when they leave or the lane is closed.
    pub(crate) fn next_entry(&self) -> Option<Typed> {
        self.peer.inputs.next(self.session())
    }

    /// What came back from the background while nothing runs: a task of its own, after what
    /// the person queued.
    pub(crate) fn background(&self, text: &str) {
        self.peer.inputs.background(self.session(), text);
    }

    /// What the person sent to the task running, taken (and shown as theirs).
    pub(crate) fn steered(&self) -> Vec<String> {
        self.peer.inputs.steered(self.session())
    }

    /// Whether the person sent the task running words it has not read.
    pub(crate) fn steering(&self) -> bool {
        self.peer.inputs.steering(self.session())
    }

    /// A guard: when it drops, the lane's entries go with it.
    pub(crate) fn ends(&self) -> Ends {
        Ends(self.clone())
    }

    /// Whether an effect may happen; a stopped task withdraws the question, and it is a no.
    pub(crate) fn approve(
        &self,
        tool: &str,
        summary: &str,
        again: &str,
        stopped: &dyn Fn() -> bool,
    ) -> Approval {
        let asked = Asked::Approve {
            tool: tool.into(),
            summary: summary.into(),
            again: again.into(),
        };
        match self.ask(asked, Some((stopped, STOP_FALLBACK))) {
            Some(Reply::Approval(approval)) => approval,
            _ => Approval::No(None),
        }
    }

    /// The `at`th of the model's `questions`; `None` when it was skipped or the task stopped.
    pub(crate) fn question(
        &self,
        questions: &[contracts::person::Question],
        at: usize,
        stopped: &dyn Fn() -> bool,
    ) -> Option<contracts::person::Answer> {
        let question = super::wire::question(questions.get(at)?);
        let headers = match questions.iter().all(|q| q.header.is_empty()) {
            true => vec![],
            false => questions.iter().map(|q| q.header.clone()).collect(),
        };
        let stopped = Some((stopped, STOP_FALLBACK));
        let of = questions.len();
        let asked = Asked::Question {
            question,
            at,
            of,
            headers,
        };
        match self.ask(asked, stopped) {
            Some(Reply::Question(answer)) => answer.map(super::wire::answer),
            _ => None,
        }
    }

    pub(super) fn typed(&self, prompt: &str, hidden: bool, until: Until<'_>) -> Option<String> {
        let prompt = prompt.into();
        match self.ask(Asked::Line { prompt, hidden }, until) {
            Some(Reply::Line(line)) => line,
            _ => None,
        }
    }

    /// `asked`, and its reply; `None` once it was withdrawn ([`Peer::abandon`]), or once
    /// `until` says so (looked at when rung, and at least as often as it says), which
    /// withdraws it.
    pub(super) fn ask(&self, asked: Asked, until: Until<'_>) -> Option<Reply> {
        let id = self.peer.next.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = sync_channel(1);
        let lane = self.lane.clone();
        {
            let mut table = self.peer.asked();
            let closed = table.left || lane.as_deref().is_some_and(|s| table.abandoned.contains(s));
            if closed {
                return None;
            }
            table.waiting.insert(id, (lane, reply));
        }
        let session = self.session().to_owned();
        self.peer.send(ToClient::Ask { id, session, asked });
        let reply = wait(&answer, until);
        // Withdrawn, by its stop or by `abandon`: the interface is told by the thread that asked,
        // so it always reaches it after the question.
        if reply.is_none() {
            self.peer.asked().waiting.remove(&id);
            self.peer.send(ToClient::Resolved { id });
        }
        reply
    }
}

/// The lane's end, however it ends: its queue is forgotten, then what runs lets it go. What is
/// typed while the lane is still listed as working is refused by the queue that forgot it.
pub(crate) struct Ends(Ui);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.peer.inputs.forget(self.0.session());
        self.0.peer.work.ended(self.0.session());
    }
}

/// What ends a question besides its reply, and how often it is looked at unrung.
pub(super) type Until<'a> = Option<(&'a dyn Fn() -> bool, Duration)>;

/// The reply to the question `answer` waits on: asleep until [`ring`] rings (a reply, a
/// withdrawal, a stop), or `until`'s interval passes.
fn wait(answer: &Receiver<Reply>, until: Until<'_>) -> Option<Reply> {
    loop {
        // Read before looking, so a ring between the look and the wait is not missed.
        let rung = BELL.rung();
        match answer.try_recv() {
            Ok(reply) => return Some(reply),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => {}
        }
        if until.is_some_and(|(over, _)| over()) {
            return None;
        }
        // A poisoned bell still rings: the next look reads the state again.
        BELL.wait(rung, until.map(|(_, every)| every));
    }
}

#[cfg(test)]
#[path = "ui_tests.rs"]
mod tests;
