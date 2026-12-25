//! [`Rig`]: the built agent of a lane and what a task needs around it, built by [`drive`] from
//! what `assemble` and `equip` made, and the work run with it.

use std::sync::Mutex;
use std::sync::atomic::AtomicU64;

use agent::agent::Agent;
use agent::conversation::Conversation;
use contracts::advice::Advisor;
use contracts::history::Session;
use contracts::hooks::Hooks;
use contracts::shape::Shape;
use contracts::tool::Tool;

use super::{Base, Lane, Seat, Shared};
use crate::agents::fork::Recording;
use crate::agents::{AgentsTool, Registry};
use crate::brake::Brake;
use crate::choice::Choice;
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
    /// The model's context window, for the agents (set at each task).
    pub window: &'a AtomicU64,
    /// The model the requests go to, for the agents (set at each task).
    pub model: &'a Mutex<String>,
    /// Each task of the conversation, oldest first, and where the conversation stood before it:
    /// what `/rewind` goes back to.
    pub checkpoints: Vec<crate::checkpoints::Task>,
    /// What the session's tasks spent, and when it began: `/usage`.
    pub spent: contracts::chat::Spend,
    pub begun: std::time::Instant,
    pub session: Session,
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
    /// The threads asking for the session's title: the lane's, joined when it ends.
    pub titling: &'a mut Titling,
    /// The decision model's advice, told the levels it may pick at each task.
    pub advice: Option<&'a crate::advice::Advice<'a>>,
    pub mcp: Option<&'a tools::mcp::Bash<'a>>,
}

/// The `bash` tool's MCP action over `pool`'s servers, beside the lane's `shell`, on the lane's
/// gate, the session's workspace and its client for servers over HTTP.
fn bridge<'t>(
    base: &'t Base,
    pool: &'t tools::mcp::Pool,
    shell: &'t dyn Tool,
    hidden: &'t (dyn Fn() -> Vec<String> + Sync),
) -> tools::mcp::Bash<'t> {
    tools::mcp::Bash {
        shell,
        pool,
        workspace: &base.shared.workspace,
        gate: base.gate,
        web: &base.shared.web,
        hidden,
        stopped: base.stopped,
    }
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
    let (mcp, hooks) = plugged(base, &session, mcp);
    // Dropped last, however the lane ends, once the scope below has joined every thread of the
    // lane (its agents, its monitors, its titles): what it had waiting goes with it, and the
    // interface is told it ended after the last word of any of them (what is told after the end,
    // the ring would keep as the state of a session gone).
    let _ended = ui.as_ref().map(Ui::ends);
    std::thread::scope(|scope| {
        // Dropped after the guard (made before it): the jobs and the agents are stopped first.
        let mut titling = Titling::new(base.namer.cloned());
        // Inside the scope: it is dropped while unwinding, before the scope waits for threads.
        let _ending = Ending {
            jobs: lane.jobs,
            registry: lane.registry,
        };
        let agents = AgentsTool {
            kit: lane.kit,
            registry: lane.registry,
            scope,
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
            schedule(scope, base, lane);
        }
        // The main agent's exchanges, kept for the agents it forks.
        let recording = Recording {
            inner: base.brake,
            forks: &lane.kit.forks,
        };
        lane.tools.with_jobs(&shells, |own| {
            let hidden = || lock(lane.hidden).clone();
            let bridge = (mcp.as_deref().zip(own.first()))
                .map(|(pool, shell)| bridge(base, pool, *shell, &hidden));
            let tools = toolset(own, bridge.as_ref(), base, lane, [&agents, &jobs_tool]);
            let agent = Agent {
                chat: &recording,
                tools: &tools,
                context: context.get(),
                max_turns: lane.kit.max_turns,
                observer: base.output,
                schema: schema.as_ref().map(|schema| schema as &dyn Shape),
                inbox: Some(lane.inbox),
                window: 0,
                model: String::new(),
                strategy: lane.kit.strategy,
                advisor: lane.kit.advice.map(|advice| advice as &dyn Advisor),
                hooks: shared.plugins.any().then_some(&hooks as &dyn Hooks),
            };
            // Known since the context was read above.
            if let Some(said) = context.left_out() {
                log::warn!("{}", said.trim_end());
                base.output.note(said);
            }
            let mut rig = Rig {
                agent,
                shared,
                output: base.output,
                brake: base.brake,
                interrupt: base.interrupt,
                agents: lane.registry,
                jobs: lane.jobs,
                window: lane.kit.window,
                model: lane.kit.model,
                checkpoints: vec![],
                spent: contracts::chat::Spend::default(),
                begun: std::time::Instant::now(),
                session,
                conversation: None,
                mode: base.mode,
                told: shared.started.clone(),
                ui,
                attached: vec![],
                opening: crate::plugins::Opening::New,
                choice: shared.choice.clone(),
                live: base.live,
                hidden: lane.hidden,
                meta: crate::meta::Kept::new(record),
                titling: &mut titling,
                advice: lane.kit.advice,
                mcp: bridge.as_ref(),
            };
            let code = work(&mut rig);
            rig.agents.settle();
            code
        })
    })
}

/// The plugins' part of a lane (G1-G7): what did not load told, their servers (G4) already in the
/// seat's `mcp` or alone where it brings none, and the main agent's hooks (G5).
fn plugged<'a>(
    base: &Base<'a>,
    session: &Session,
    mcp: Option<std::sync::Arc<tools::mcp::Pool>>,
) -> (
    Option<std::sync::Arc<tools::mcp::Pool>>,
    crate::plugins::Hooked<'a>,
) {
    let plugins = base.shared.plugins;
    if let Some(problems) = plugins.untold() {
        base.output.note(&problems);
    }
    let hooks = crate::plugins::Hooked {
        plugins,
        session: session.id.clone(),
        cwd: base.shared.workspace.root().to_path_buf(),
        who: crate::plugins::Who::Root,
        interrupt: base.interrupt,
        say: Box::new(|said| base.output.note(said)),
    };
    (
        mcp.or_else(|| plugins.pool().map(std::sync::Arc::new)),
        hooks,
    )
}

/// Ends the session's background work when it is dropped.
struct Ending<'a> {
    jobs: &'a Jobs<'a>,
    registry: &'a Registry,
}

/// The main agent's tools: the lane's own, its shell bridged to MCP when the client gave servers,
/// then `ask` where someone answers, and `rest` (agents and jobs). Their specs are kept once per
/// lane for the agents it forks: `drive` runs once per `assemble`, so the cell is empty here.
fn toolset<'t>(
    own: &[&'t dyn Tool],
    bridge: Option<&'t tools::mcp::Bash<'t>>,
    base: &'t Base,
    lane: &Lane,
    rest: [&'t dyn Tool; 2],
) -> Vec<&'t dyn Tool> {
    let mut tools: Vec<&dyn Tool> = own.to_vec();
    if let (Some(bridge), Some(shell)) = (bridge, tools.first_mut()) {
        *shell = bridge;
    }
    if base.shared.asks {
        tools.push(base.ask);
    }
    tools.extend(rest);
    let _ = lane
        .kit
        .main
        .set(tools.iter().map(|tool| tool.spec()).collect());
    tools
}

/// Starts the lane's scheduler thread; a session without one is told its schedules will not run.
fn schedule<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    base: &'scope Base,
    lane: &'scope Lane,
) {
    let thread = std::thread::Builder::new().name("llx-scheduler".into());
    if let Err(why) = thread.spawn_scoped(scope, || lane.jobs.tick()) {
        let said = format!("llx: schedules will not run in this session (no thread: {why})");
        base.output.note(&said);
    }
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.jobs.close();
        self.registry.stop_all();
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

    /// The conversation the next task goes on from, told first when the mode changed since the
    /// model last heard of it (in the context, or in an earlier note). Nothing is said when it
    /// did not change, so the conversation's prefix stays the same for the prompt cache.
    pub(crate) fn told_of_mode(&mut self) -> Option<Conversation> {
        let conversation = self.conversation.take();
        let mode = self.mode.get();
        if mode == self.told {
            return conversation;
        }
        let note = mode::notice(&mode, self.shared.terminal, self.shared.asks);
        self.told = mode;
        Some(self.agent.tell(conversation, &note))
    }
}
