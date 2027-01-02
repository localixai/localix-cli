//! One task of an agent, on its own thread: its conversation goes on (or opens with a brief), its
//! answer is posted to the main agent, and the task is recorded in its session.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use agent::agent::{Agent, Rules, Run};
use agent::conversation::Conversation;
use agent::observer::Observer as _;
use contracts::chat::Message;
use contracts::history::{HistoryError, Record, Session, Turn};

use super::inbox::{AgentInbox, Letters};
use super::kit::{Kit, Tools, own_call};
use super::part::{Does, Own};
use super::watch::{ChildRecovery, Labeled, Stoppable, Watch, account, commit_child_wal};
use super::{Assigned, Registry, RunState};
use crate::brake::{Halt, Limits};
use crate::mode;
use crate::output::Written;
use crate::sync::lock;
use protocol::{End, Event};

/// An agent at work, until its work ends, however it ends: one whose thread panics is waited for
/// no more than one that answered.
pub(super) struct Working<'a> {
    pub(super) registry: &'a Registry,
    pub(super) id: &'a str,
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        let mut state = self.registry.lock();
        if let Some(child) = (state.children.iter_mut()).find(|c| c.session.id == self.id) {
            child.run = RunState::Idle;
            // Its split may have ended after `keep` looked, as its session was written: looked at
            // here again, or it would stay open, in the place of an agent of the next task.
            if child.part.as_ref().is_some_and(|given| given.leaves) {
                child.open = false;
                child.conversation = None;
            }
        }
        drop(state);
        self.registry.changed.notify_all();
    }
}

/// What an agent takes along as it begins a task.
struct Taken {
    session: Session,
    conversation: Option<Conversation>,
    brief: Option<String>,
    part: Option<Assigned>,
    told: mode::Mode,
    stop: Arc<AtomicBool>,
    letters: Arc<Letters>,
}

fn taken(registry: &Registry, id: &str) -> Option<Taken> {
    let mut state = registry.lock();
    let child = state.children.iter_mut().find(|c| c.session.id == id)?;
    Some(Taken {
        session: child.session.clone(),
        conversation: child.conversation.take(),
        brief: child.brief.take(),
        part: child.part.clone(),
        told: child.told.clone(),
        stop: Arc::clone(&child.stop),
        letters: Arc::clone(&child.letters),
    })
}

type OpenedWal = Result<(u64, Box<dyn Record>), HistoryError>;

/// Open the subagent's WAL session and write `task_begin` before running so steps survive crashes.
fn open_wal(kit: &Kit, session: &Session, goal: &str, model: &str) -> OpenedWal {
    let task_id = (session.turns.len() + 1) as u64;
    let record = kit.history.hold(session)?;
    record.begin_task(task_id, goal, model, crate::clock::now())?;
    Ok((task_id, record))
}

/// Give the agent with session `id` the task `message`, and post its answer.
pub(super) fn work(kit: &Kit, registry: &Registry, id: &str, message: &str) {
    // Over once the answer is posted: a wait that sees no agent working finds it.
    let _working = Working { registry, id };
    let Some(taken) = taken(registry, id) else {
        return;
    };
    let flag = Arc::clone(&taken.stop);
    let stop = || (kit.stopped)() || flag.load(Ordering::SeqCst);
    let started = Instant::now();
    let model = lock(kit.model).clone();
    let wal = open_wal(kit, &taken.session, message, &model.id)
        .inspect_err(|e| log::warn!("subagent {id} session WAL could not open: {e}"));
    let now = kit.mode.get();
    let (run, owes, wal_dirty, failed_steps) = run_task(
        kit,
        (id, message),
        taken,
        &stop,
        (&model, now.clone()),
        wal.as_ref().ok().map(|(t, r)| (*t, r.as_ref(), started)),
    );
    let halt = stop().then_some(Halt::Interrupted);
    // An agent's task has no limits of its own.
    let status = crate::commands::run::Ended::of(&run.status, None, halt, Limits::default()).status;
    let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    // Said as the agent began to wait, and nothing came: its view has the words already.
    if let Some(ui) = kit.output.ui() {
        let lane = ui.for_lane(id);
        if !run.shown {
            lane.send(Event::Answer(run.answer.clone()));
        }
        lane.send(Event::TaskEnded(End {
            status: status.to_string(),
            millis,
            turns: run.spend.calls,
            speed: run.spend.writing.per_second(),
            cost: run.spend.cost,
        }));
    }
    keep(
        registry,
        (id, message, kit.workspace.root().display().to_string()),
        run,
        (status, halt),
        (now, owes),
        (wal, wal_dirty, failed_steps),
    );
}

fn run_task(
    kit: &Kit,
    (id, message): (&str, &str),
    taken: Taken,
    stop: &(dyn Fn() -> bool + Sync),
    (model, now): (&contracts::catalog::ModelEntry, mode::Mode),
    journal: Option<(u64, &dyn Record, Instant)>,
) -> (Run, bool, Option<String>, Vec<crate::output::FailedStep>) {
    let (name, conversation, brief, part, told, letters) = (
        taken.session.name,
        taken.conversation,
        taken.brief,
        taken.part,
        taken.told,
        taken.letters,
    );
    let gate = Labeled {
        inner: kit.gate,
        label: name.clone(),
    };
    let tools = Tools::new(kit, &gate, stop);
    let watch = Watch {
        output: kit.output,
        id,
        name: &name,
        written: Written::default(),
        patches: AtomicUsize::new(0),
        journal,
        call_started: Default::default(),
        wal_error: Default::default(),
        failed_steps: Default::default(),
    };
    let run_own = |command: &str, limit: u64| {
        let call = own_call(command, limit);
        watch.call(&call);
        let outcome = tools.hooked(kit.hooks, &call);
        watch.result(&call, &outcome);
        outcome.map_or_else(|e| e.to_string(), |o| o.report)
    };
    let does = Does {
        run: &run_own,
        patches: &|| watch.patches.load(Ordering::SeqCst),
    };
    let own = part.map(|given| match brief {
        Some(_) => Own::new(given.part, read(conversation.as_ref()), kit.workspace, does),
        None => Own::again(given.part, kit.workspace, does),
    });
    let inbox = AgentInbox {
        letters: &letters,
        watch: &watch,
        part: own.as_ref(),
    };
    let chat = Stoppable {
        inner: kit.chat,
        stop,
    };
    watch.show(Event::TaskStarted(message.to_string()));
    let run = tools.as_main(|tools| {
        let agent = Agent {
            chat: &chat,
            tools,
            rules: Rules::Full,
            context: kit.context.get(),
            max_turns: kit.max_turns,
            window: model.context,
            price: model.price,
            model: model.id.clone(),
            strategy: kit.strategy,
            observer: &watch,
            schema: None,
            inbox: Some(&inbox),
            hooks: kit.hooks,
        };
        let mut said: Vec<String> = brief.into_iter().collect();
        if now != told {
            said.push(mode::notice(&now, kit.terminal, false));
        }
        let conv = if said.is_empty() {
            conversation
        } else {
            Some(agent.tell(conversation, &said.join("\n\n")))
        };
        agent.run(conv, message, &[])
    });
    (
        run,
        own.as_ref().is_some_and(Own::owes),
        lock(&watch.wal_error).take(),
        std::mem::take(&mut *lock(&watch.failed_steps)),
    )
}

/// What `conversation` has read: what its calls gave.
fn read(conversation: Option<&Conversation>) -> String {
    conversation
        .map(Conversation::messages)
        .unwrap_or_default()
        .iter()
        .filter_map(|m| {
            if let Message::ToolResult { content, .. } = m {
                Some(content.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Put the agent's conversation back, record its task, count its spend and post its answer: the
/// task ended as `status` says, and `halt` says whether it was stopped. The registry is locked
/// to change it only: the session is saved and the answer posted after (R6).
fn keep(
    registry: &Registry,
    (id, message, workspace): (&str, &str, String),
    mut run: Run,
    (status, halt): (&str, Option<Halt>),
    (told, owes): (mode::Mode, bool),
    (wal, wal_dirty, failed_steps): (OpenedWal, Option<String>, Vec<crate::output::FailedStep>),
) {
    let at = crate::clock::now();
    let turn = Turn {
        goal: message.to_string(),
        answer: run.answer.clone(),
        status: status.to_string(),
        at,
        workspace,
        steps: vec![],
    };
    let recovery = (wal_dirty.is_some()
        || !failed_steps.is_empty()
        || run.conversation.persisted() < run.conversation.messages().len())
    .then(|| ChildRecovery::capture(&run.conversation));
    let recorded = {
        let mut state = registry.lock();
        state.spent.absorb(&run.spend);
        (state.children.iter_mut().find(|c| c.session.id == id)).map(|child| {
            child.run = RunState::Finishing;
            child.told = told;
            child.status = status.to_string();
            let heard = child.open;
            if let Some(assigned) = &mut child.part {
                assigned.owes = owes;
                child.open &= !assigned.leaves;
            }
            if child.open {
                if recovery.is_none() {
                    run.conversation
                        .set_persisted(run.conversation.messages().len());
                }
                child.conversation = Some(run.conversation);
            }
            child.session.record(turn.clone());
            // Kept for the work done after the lock, with what the main agent sent after the
            // agent's last look at its letters.
            let unread = child.letters.take();
            // What to do with one that stopped is the split's to say.
            let stays = child.open && child.part.is_none();
            (child.session.name.clone(), unread, heard, stays)
        })
    };
    let Some((name, unread, heard, stays)) = recorded else {
        return;
    };
    let saved = commit_child_wal(wal, &failed_steps, recovery, (status, &run.answer, at));
    if let Ok(seq) = &saved
        && let Some(child) = registry
            .lock()
            .children
            .iter_mut()
            .find(|c| c.session.id == id)
    {
        child.session.seq = child.session.seq.max(*seq);
        if let Some(conv) = &mut child.conversation {
            conv.set_persisted(conv.messages().len());
        }
    }
    let mut answer = account(&run.status, run.answer.trim(), halt);
    if stays && answer != run.answer.trim() {
        answer.push_str(" Its conversation is kept: `send` to go on with it, or leave it.");
    }
    if !unread.is_empty() {
        let _ = write!(
            answer,
            "\n\n(it ended before reading: {}; `send` again to have it act on them)",
            unread.join(" | ")
        );
    }
    if let Err(error) = saved {
        let _ = write!(answer, "\n\n(its session was not saved: {error})");
    }
    if heard {
        let came = crate::arrivals::report(&name, id, status, &answer);
        registry.queue.post(came);
    }
}
