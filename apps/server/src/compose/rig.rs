//! [`Rig`]: the built agent of a lane and what a task needs around it, built by [`drive`] from
//! what `assemble` and `equip` made, and the work run with it.

use std::sync::Mutex;

use agent::agent::{Agent, Rules};
use agent::conversation::Conversation;
use contracts::catalog::ModelEntry;
use contracts::catalog::Price;
use contracts::history::Session;
use contracts::hooks::Hooks;
use contracts::shape::Shape;
use contracts::tool::Tool;

use super::offer::{Offer, Offers};
use super::{Base, Lane, Seat, Shared};
use crate::agents::fork::Recording;
use crate::agents::{AgentsTool, Registry};
use crate::brake::Brake;
use crate::choice::Choice;
use crate::context::late::Late;
use crate::interrupt::Interrupt;
use crate::jobs::{Jobs, JobsTool, Shells};
use crate::live::LiveChat;
use crate::meta::title::Titling;
use crate::mode::{self, Mode, ModeCell};
use crate::output::Output;
use crate::providers::Provider;
use crate::server::Ui;
use crate::shape::Checked;
use crate::sync::lock;
use protocol::Event;

/// The built agent and what a task needs around it; one per lane, for every task it runs.
pub(crate) struct Rig<'a> {
    pub agent: Agent<'a>,
    /// What the session's lanes share: the options, the workspace, the session store, the modes
    /// (the command line's rules joined to each).
    pub shared: &'a Shared,
    pub output: &'a Output,
    pub brake: &'a Brake<'a>,
    /// Whether the person stopped the task running.
    pub interrupt: &'a Interrupt,
    /// The agents the session started: let go with it, and what they spend is the task's.
    pub agents: &'a Registry,
    /// The monitors and schedules running in the background.
    pub jobs: &'a Jobs<'a>,
    /// The model the requests go to, for the agents and the tools (set at each task).
    pub model: &'a Mutex<ModelEntry>,
    /// Each task of the conversation, oldest first, and where the conversation stood before it:
    /// what `/rewind` goes back to.
    pub checkpoints: Vec<crate::checkpoints::Task>,
    /// What the session's tasks spent, and when it began: `/usage`.
    pub spent: contracts::chat::Spend,
    pub begun: std::time::Instant,
    pub session: Session,
    /// What a conversation of the session opens with after its rules.
    pub context: &'a Late,
    /// The conversation so far: the next task goes on from it.
    pub conversation: Option<Conversation>,
    /// The mode now: the gate and the person read it at each question.
    pub mode: &'a ModeCell,
    /// The mode the model last heard of.
    pub told: Mode,
    /// The interface the session is shown in, at a terminal.
    pub ui: Option<Ui>,
    /// The pictures the person attached to the next task.
    pub attached: Vec<std::path::PathBuf>,
    /// Where the plugins' `SessionStart` stands for this session: it runs once, refused prompt or
    /// not, and what it added waits for the first prompt taken.
    pub opening: crate::plugins::Opening,
    /// What the agent thinks with now.
    pub choice: Choice,
    pub live: Option<&'a LiveChat>,
    /// What commands never see, read at each command.
    pub hidden: &'a Mutex<Vec<String>>,
    /// The session as it is written: each task, and what is made of it in the background.
    pub meta: crate::meta::Kept,
    /// When true, the next task replaces an older workspace's persisted conversation with a fresh
    /// WAL snapshot instead of appending a duplicate system prompt.
    pub reset_wal: bool,
    /// When true, restore repaired open calls or reordered results and the next task must write a
    /// `Replace` snapshot before `TaskBegin` so the WAL matches memory without duplicates (P1-A).
    pub snapshot_wal: bool,
    /// The threads asking for the session's title: the lane's, joined when it ends.
    pub titling: &'a mut Titling,
    pub offer: Offer<'a>,
}

/// The agent built from `base` and `lane` with `seat`'s session, and `work` run with it. The
/// agents' threads end with the session at the latest: each task waits for its own. The guard
/// ends the jobs and stops the agents even when the session unwinds from a panic, or the scope
/// would wait for their threads for ever; a title still asked for is waited for after it, and
/// the lane's end is told its interface once the scope has joined every thread of the lane, so
/// nothing of it (a title, a monitor's last jobs) comes after its end.
pub(super) fn drive(
    base: &Base,
    lane: &Lane,
    seat: Seat,
    work: impl FnOnce(&mut Rig) -> i32,
) -> i32 {
    let Seat {
        context,
        session,
        record,
        ui,
        schema,
        mcp,
        mode: _,
    } = seat;
    let unchecked = schema.as_ref().and_then(Checked::unchecked_note);
    unchecked.inspect(|note| base.output.note(note));
    let shared = base.shared;
    let hooks = plugged(base, &session);
    let hooks = shared.plugins.any().then_some(&hooks as &dyn Hooks);
    let offers = Offers::new(base, lane, mcp, hooks);
    // Dropped last, however the lane ends, once the scope below has joined every thread of the
    // lane (its agents, its monitors, its titles): what it had waiting goes with it, and the
    // interface is told it ended after the last word of any of them (what is told after the end,
    // the ring would keep as the state of a session gone).
    let _ended = ui.as_ref().map(Ui::ends);
    std::thread::scope(|scope| {
        // Dropped after the guard (made before it): the jobs and the agents are stopped first.
        let mut titling = Titling::new(base.namer.cloned());
        // Inside the scope: it is dropped while unwinding, before the scope waits for threads.
        let _ending = super::Ending {
            jobs: lane.jobs,
            registry: lane.registry,
        };
        let agents = AgentsTool {
            kit: lane.kit,
            registry: lane.registry,
            scope,
            hooks,
        };
        lane.registry.adopt(&session.id, base.output);
        let jobs_tool = JobsTool {
            jobs: lane.jobs,
            scope,
        };
        let shells = Shells {
            jobs: lane.jobs,
            scope,
        };
        if shared.asks && ui.as_ref().is_none_or(Ui::opens_idle_work) {
            super::schedule(scope, base, lane);
        }
        // The main agent's exchanges, kept for the agents it forks.
        let recording = Recording {
            inner: base.brake,
            forks: &lane.kit.forks,
        };
        let rest: [&dyn Tool; 2] = [&agents, &jobs_tool];
        lane.tools.with_jobs(&shells, |own| {
            offers.with([own, &rest], |offer| {
                if let Some(said) = context.left_out() {
                    log::warn!("{}", said.trim_end());
                    base.output.note(said);
                }
                let mut session = session;
                let restored = restore(&mut session, shared.workspace.root());
                let (agent, told) = make_agent(
                    &recording,
                    &offer,
                    &context,
                    (base, lane),
                    (schema.as_ref(), hooks),
                    (&session, restored.0.is_some()),
                );
                let mut rig = Rig {
                    agent,
                    shared,
                    output: base.output,
                    brake: base.brake,
                    interrupt: base.interrupt,
                    agents: lane.registry,
                    jobs: lane.jobs,
                    model: lane.kit.model,
                    checkpoints: restored.1,
                    spent: contracts::chat::Spend::default(),
                    begun: std::time::Instant::now(),
                    session,
                    context: &context,
                    conversation: restored.0,
                    mode: base.mode,
                    told,
                    ui,
                    attached: vec![],
                    opening: crate::plugins::Opening::New,
                    choice: shared.choice.clone(),
                    live: base.live,
                    hidden: lane.hidden,
                    meta: crate::meta::Kept::new(record),
                    reset_wal: restored.2,
                    snapshot_wal: restored.3,
                    titling: &mut titling,
                    offer,
                };
                let code = work(&mut rig);
                rig.agents.settle();
                code
            })
        })
    })
}

/// Build the lane's `Agent`, restoring saved `lean` rules/context and last-told mode on resume.
fn make_agent<'a>(
    chat: &'a Recording<'a>,
    offer: &Offer<'a>,
    context: &'a Late,
    (base, lane): (&'a Base<'a>, &'a Lane<'a>),
    (schema, hooks): (Option<&'a Checked>, Option<&'a dyn Hooks>),
    (session, resumed): (&Session, bool),
) -> (Agent<'a>, Mode) {
    let lean = resumed && session.lean;
    let rules = if lean { Rules::Lean } else { Rules::Full };
    let agent = Agent {
        chat,
        tools: offer.own(rules),
        rules,
        context: if lean { context.plain() } else { context.get() },
        max_turns: lane.kit.max_turns,
        observer: base.output,
        schema: schema.map(|schema| schema as &dyn Shape),
        inbox: Some(lane.inbox),
        window: 0,
        price: Price::Even,
        model: String::new(),
        strategy: lane.kit.strategy,
        hooks,
    };
    let told = resumed
        .then(|| base.shared.modes.named(&session.mode))
        .flatten()
        .unwrap_or_else(|| base.shared.started.clone());
    (agent, told)
}

type Restored = (
    Option<Conversation>,
    Vec<crate::checkpoints::Task>,
    bool,
    bool,
);

/// Restore a WAL session's full conversation and `/rewind` checkpoints when resuming in the same
/// workspace (K8), moving `session.conversation` out to avoid holding two copies in memory.
/// Resuming from a different workspace returns `reset_wal = true` when old messages existed so the
/// next task writes a clean WAL snapshot instead of appending a second system prompt; repairing
/// open calls or reordered parallel results returns `snapshot_wal = true` (P1-A).
fn restore(session: &mut Session, root: &std::path::Path) -> Restored {
    let place = session.conversation_place();
    let same_place = place.is_empty() || place == root.display().to_string();
    let messages = std::mem::take(&mut session.conversation);
    if messages.is_empty() {
        return (None, vec![], false, false);
    }
    if !same_place {
        session.turn_places.fill(None);
        return (None, vec![], true, false);
    }
    let prior = std::mem::take(&mut session.conversation_prior);
    let (conversation, mutated) = agent::conversation::restore_session(
        messages,
        &session.conversation_places,
        session.conversation_next_place,
        session.conversation_note,
        &prior,
        "The previous run ended before this call's result was recorded; it may have already run \
         or partially completed. Check current state before repeating it.",
    );
    let max_place = conversation.place();
    let checkpoints = std::mem::take(&mut session.checkpoints)
        .into_iter()
        .filter(|cp| cp.at <= max_place)
        .map(|cp| crate::checkpoints::Task {
            goal: cp.goal,
            at: cp.at,
        })
        .collect();
    (Some(conversation), checkpoints, false, mutated)
}

/// The plugins' part of a lane (G1-G7) beside its servers: what did not load told, and the main
/// agent's hooks (G5).
fn plugged<'a>(base: &Base<'a>, session: &Session) -> crate::plugins::Hooked<'a> {
    let plugins = base.shared.plugins;
    if let Some(problems) = plugins.untold() {
        base.output.note(&problems);
    }
    crate::plugins::Hooked {
        plugins,
        session: session.id.clone(),
        cwd: base.shared.workspace.root().to_path_buf(),
        who: crate::plugins::Who::Root,
        interrupt: base.interrupt,
        say: Box::new(|said| base.output.note(said)),
    }
}

impl Rig<'_> {
    /// Keep the variables of `provider`'s key from commands too, from the next command on: a
    /// provider chosen after the session began. Those of the one before stay hidden.
    pub(crate) fn hide_for(&self, provider: &Provider) {
        let mut hidden = lock(self.hidden);
        for name in provider.hidden() {
            if !hidden.contains(&name) {
                hidden.push(name);
            }
        }
    }

    /// Work in `mode` from the next question on.
    pub(crate) fn switch(&mut self, mode: Mode) {
        let name = mode.name().to_string();
        self.mode.set(mode);
        if let Some(ui) = &self.ui {
            ui.send(Event::Mode(name));
        }
    }

    /// How a conversation that began now would be asked.
    pub(crate) fn rules(&self) -> Rules {
        let shared = self.shared;
        let here = || (self.choice.provider).on_this_machine(shared.workspace.env());
        crate::lean::rules(shared.options.lean, here)
    }

    /// A conversation that begins is asked as its model is (K10), and keeps to it: the start of its
    /// prompt is what the cache holds (C4).
    pub(crate) fn settle(&mut self) {
        if self.conversation.is_none() {
            self.agent.rules = self.rules();
            self.agent.context = match self.agent.rules {
                Rules::Full => self.context.get(),
                Rules::Lean => self.context.plain(),
            };
        }
    }

    /// The conversation the next task goes on from, told first when the mode changed since the
    /// model last heard of it (in the context, or in an earlier note), or when `/rewind` cleared
    /// the conversation while pre-conversation active turns remain (Round 5 P3 #1). Nothing is
    /// said when unchanged, so the conversation's prefix stays the same for the prompt cache.
    pub(crate) fn told_of_mode(&mut self) -> Option<Conversation> {
        let mut conversation = self.conversation.take();
        if conversation.is_none()
            && !self.agent.context.now.contains("<previous_session")
            && let Some(block) =
                crate::context::earlier_block(&self.session, self.shared.workspace.root())
        {
            conversation = Some(self.agent.tell(None, &block));
        }
        let mode = self.mode.get();
        if mode == self.told {
            return conversation;
        }
        let note = mode::notice(&mode, self.shared.terminal, self.shared.asks);
        self.told = mode;
        Some(self.agent.tell(conversation, &note))
    }
}
