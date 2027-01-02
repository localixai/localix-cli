use std::collections::VecDeque;

use contracts::chat::{Chat, ChatError, Completion, Message, Request};
use serde_json::json;

use super::*;
use crate::picker::{Lines, Picker};
use crate::testing::{answers, composed, composed_with};

/// A person who picks from a script; the labels of each list shown.
struct Picks(VecDeque<Option<usize>>, Vec<Vec<String>>);

impl Picker for Picks {
    fn pick(&mut self, _: &str, items: &[Item]) -> Option<usize> {
        self.1
            .push(items.iter().map(|item| item.label.clone()).collect());
        self.0.pop_front().flatten()
    }
}

fn picks(script: &[Option<usize>]) -> Picks {
    Picks(script.iter().copied().collect(), vec![])
}

impl Lines for Picks {
    fn secret(&mut self, _: &str) -> Option<String> {
        None
    }
}

fn change(command: &str) -> Completion {
    crate::testing::call("b", "bash", json!({"command": command}))
}

#[test]
fn rewinding_goes_back_in_the_conversation_and_leaves_the_files() {
    let mut replies = vec![change("echo 1 > a.txt")];
    replies.extend(answers(1));
    replies.push(change("echo 2 > a.txt"));
    replies.extend(answers(1));
    composed(crate::modes::built("bypass"), true, replies, |rig| {
        rig.task("make a");
        let after_first = rig.conversation.as_ref().unwrap().messages().len();
        rig.task("change a");
        let file = rig.shared.workspace.root().join("a.txt");
        // The newest task first: back to before "change a".
        let said = steps(rig, &mut picks(&[Some(0)]));
        assert!(said.contains("the conversation is back"), "{said}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "2\n");
        assert_eq!(
            rig.conversation.as_ref().unwrap().messages().len(),
            after_first
        );
        // Before the first: the conversation is new.
        steps(rig, &mut picks(&[Some(0)]));
        assert!(rig.conversation.is_none());
        assert!(steps(rig, &mut picks(&[])).starts_with("Nothing to rewind"));
        0
    });
}

#[test]
fn rewinding_persists_snapshot_across_restart_including_to_first_task() {
    use contracts::history::History as _;
    let mut replies = answers(1);
    replies.extend(answers(1));
    composed(crate::modes::built("bypass"), true, replies, |rig| {
        let id = rig.session.id.clone();
        rig.task("first");
        let after_first = rig.conversation.as_ref().unwrap().messages().len();
        rig.task("second");

        // Rewind back to before "second": WAL snapshot must match in-memory conversation.
        steps(rig, &mut picks(&[Some(0)]));
        let mid = rig.shared.history.load(&id).unwrap();
        assert_eq!(mid.conversation.len(), after_first);
        assert_eq!(mid.checkpoints.len(), 1);

        // Rewind back to before "first": WAL snapshot must clear conversation (zero System msgs).
        steps(rig, &mut picks(&[Some(0)]));
        let empty = rig.shared.history.load(&id).unwrap();
        assert!(
            empty.conversation.is_empty(),
            "expected cleared conversation after rewind to task 1: {:?}",
            empty.conversation
        );
        assert!(empty.checkpoints.is_empty());
        0
    });
}

#[test]
fn rewinding_after_compaction_and_resume_truncates_at_exact_task_boundary() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let mut session = shared.history.start();
    session.workspace = shared.workspace.root().display().to_string();
    let writer = shared.history.hold(&session).unwrap();
    // Task 1: places 0..5.
    writer.begin_task(1, "task one", "m", 10).unwrap();
    writer.checkpoint("task one", 0).unwrap();
    writer.message(&Message::System("sys".into())).unwrap();
    writer
        .message(&Message::User("Goal: task one".into()))
        .unwrap();
    for i in 0..3 {
        writer.message(&Message::User(format!("t1-{i}"))).unwrap();
    }
    writer.end_task(1, "done", "ok1", 20).unwrap();
    // Task 2: starts at running place 5, adds 20 messages, compacts keeping 3 messages from
    // task 1 (places 0,1,2) and 10 messages from task 2 (places 15..25).
    writer.begin_task(2, "task two", "m", 30).unwrap();
    writer.checkpoint("task two", 5).unwrap();
    for i in 0..20 {
        writer.message(&Message::User(format!("t2-{i}"))).unwrap();
    }
    let mut kept = vec![
        Message::System("sys".into()),
        Message::User("Goal: task one".into()),
        Message::User("t1-0".into()),
    ];
    let mut places = vec![0usize, 1, 2];
    for p in 15..25 {
        kept.push(Message::User(format!("t2-kept-{p}")));
        places.push(p);
    }
    writer.snapshot(&kept, &places, 25).unwrap();
    writer.end_task(2, "done", "ok2", 40).unwrap();
    drop(writer);

    // Resume #1: run task 3 after compaction so its checkpoint is recorded in WAL running places.
    let loaded1 = shared.history.load(&session.id).unwrap();
    let seat1 = shared.seat(loaded1, None).unwrap();
    let chat1 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat1,
        Models {
            chat: &chat1,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("task three");
            0
        },
    );

    // Resume #2: `/rewind` to task 3 must keep ALL 13 pre-task-3 messages; then `/rewind` to
    // task 2 must keep ONLY the 3 pre-task-2 messages.
    let loaded2 = shared.history.load(&session.id).unwrap();
    let seat2 = shared.seat(loaded2, None).unwrap();
    let chat2 = ScriptedChat::new(vec![]);
    assemble(
        &shared,
        seat2,
        Models {
            chat: &chat2,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            steps(rig, &mut picks(&[Some(0)]));
            let before_t3 = rig.conversation.as_ref().unwrap().messages();
            assert_eq!(
                before_t3.len(),
                13,
                "rewinding to task 3 after double resume must keep all 13 messages: {before_t3:?}"
            );
            steps(rig, &mut picks(&[Some(0)]));
            let remaining = rig.conversation.as_ref().unwrap().messages();
            assert_eq!(
                remaining.len(),
                5,
                "rewinding past compaction must restore all 5 original task-1 messages: {remaining:?}"
            );
            assert!(
                !remaining
                    .iter()
                    .any(|m| matches!(m, Message::User(t) if t.starts_with("t2-"))),
                "{remaining:?}"
            );
            0
        },
    );
    let reloaded = shared.history.load(&session.id).unwrap();
    assert_eq!(reloaded.conversation.len(), 5);
}

#[test]
fn rewinding_to_an_older_task_forgets_those_after_it() {
    let mut replies = answers(1);
    replies.extend(answers(1));
    composed(crate::modes::built("bypass"), true, replies, |rig| {
        rig.task("first");
        rig.task("second");
        // The oldest of the two: the list is newest first.
        steps(rig, &mut picks(&[Some(1)]));
        assert!(rig.conversation.is_none());
        assert!(steps(rig, &mut picks(&[])).starts_with("Nothing to rewind"));
        0
    });
}

#[test]
fn background_tasks_are_listed_as_the_transcript_shows_them_and_not_put_back_in_the_prompt() {
    composed(crate::modes::built("bypass"), true, answers(2), |rig| {
        rig.task("(scheduled `hello`) say hello");
        rig.task(&crate::arrivals::monitor("ready", "met after 1 check (0 s)", "up").render());
        let (ui, frames) = crate::testing::fake_ui();
        rig.ui = Some(ui);
        let mut person = picks(&[Some(1)]);
        steps(rig, &mut person);
        assert_eq!(
            person.1[0],
            ["≋ ready · met after 1 check (0 s)", "◷ hello · say hello"]
        );
        let prefilled = (crate::testing::events(&frames).into_iter())
            .any(|(_, event)| matches!(event, Event::Prefill(_)));
        assert!(!prefilled);
        0
    });
}

/// A main agent that starts `writer` for each new task and is done once it hears back; the
/// agent is done at once.
struct Delegates;

impl Chat for Delegates {
    fn complete(&self, request: Request) -> Result<Completion, ChatError> {
        let user = |m: &Message, start: &str| matches!(m, Message::User(t) if t.starts_with(start));
        let agent = request.conversation.iter().any(|m| user(m, "You are `"));
        let new_task = request
            .conversation
            .last()
            .is_some_and(|m| user(m, "Goal:"));
        Ok(match (agent, new_task) {
            (false, true) => crate::testing::call(
                "a",
                "agents",
                json!({"action": "spawn", "task": "write it", "name": "writer"}),
            ),
            _ => answers(1).remove(0),
        })
    }
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a test picks out the variant it checks"
)]
fn rewinding_the_conversation_lets_its_agents_go() {
    composed_with(crate::modes::built("bypass"), true, &Delegates, |rig| {
        rig.task("write it with an agent");
        steps(rig, &mut picks(&[Some(0)]));
        rig.task("write it with an agent");
        let started = rig
            .conversation
            .as_ref()
            .unwrap()
            .messages()
            .iter()
            .find_map(|m| match m {
                Message::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .unwrap();
        assert!(
            started.starts_with("Started `writer` (session"),
            "{started}"
        );
        0
    });
}

#[test]
fn init_is_listed_as_the_command_typed_not_its_instruction() {
    composed(crate::modes::built("bypass"), true, answers(1), |rig| {
        rig.task(crate::commands::extras::INIT);
        let mut person = picks(&[None]);
        steps(rig, &mut person);
        assert_eq!(person.1[0], ["/init"]);
        0
    });
}

#[test]
fn a_task_pasted_with_a_tab_is_listed_with_a_space_for_it() {
    composed(crate::modes::built("bypass"), true, answers(1), |rig| {
        rig.task("run\tmake");
        let mut picks = picks(&[None]);
        steps(rig, &mut picks);
        assert_eq!(picks.1, [["run make"]]);
        0
    });
}

#[test]
fn rewind_to_first_task_does_not_reinject_rewound_turns_on_resume() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;
    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let session = shared.history.start();
    let id = session.id.clone();
    let seat = shared.seat(session, None).unwrap();
    let chat = ScriptedChat::new(answers(2));
    assemble(
        &shared,
        seat,
        Models {
            chat: &chat,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("secret cancelled task");
            rig.task("second cancelled task");
            // Rewind all the way back to before task 1 (oldest = index 1 in newest-first picker).
            steps(rig, &mut picks(&[Some(1)]));
            assert!(rig.conversation.is_none());
            0
        },
    );

    let reloaded = shared.history.load(&id).unwrap();
    assert_eq!(reloaded.turns.len(), 2, "spend accounting keeps history");
    assert!(reloaded.active_turn_list().is_empty());
    let resumed_same = crate::context::resumed("FRESH", &reloaded, shared.workspace.root());
    assert_eq!(
        resumed_same, "FRESH",
        "rewound turns must not return via <previous_session> in same workspace"
    );
    let other_dir = scratch.path().join("elsewhere");
    let resumed_other = crate::context::resumed("FRESH", &reloaded, &other_dir);
    assert_eq!(
        resumed_other, "FRESH",
        "rewound turns must not return via <previous_session> in another workspace"
    );
}

/// Fault-injecting WAL Record for testing P1 #1 write-error recovery and commit refusal.
struct FlakyRecord {
    fail_messages: std::sync::atomic::AtomicBool,
    fail_snapshots: std::sync::atomic::AtomicBool,
    snapshots: std::sync::Mutex<usize>,
    ended: std::sync::Mutex<Vec<u64>>,
}

impl contracts::history::Record for FlakyRecord {
    fn turn(&self, _: &contracts::history::Turn) -> Result<(), contracts::history::HistoryError> {
        Ok(())
    }
    fn title(&self, _: &str) -> Result<(), contracts::history::HistoryError> {
        Ok(())
    }
    fn message(&self, _: &Message) -> Result<(), contracts::history::HistoryError> {
        if self.fail_messages.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(contracts::history::HistoryError::Write("ENOSPC".into()));
        }
        Ok(())
    }
    fn snapshot(
        &self,
        _: &[Message],
        _: &[usize],
        _: usize,
    ) -> Result<(), contracts::history::HistoryError> {
        if self
            .fail_snapshots
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(contracts::history::HistoryError::Write(
                "ENOSPC snapshot".into(),
            ));
        }
        *crate::sync::lock(&self.snapshots) += 1;
        Ok(())
    }
    fn end_task(
        &self,
        task_id: u64,
        _: &str,
        _: &str,
        _: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        crate::sync::lock(&self.ended).push(task_id);
        Ok(())
    }
}

struct SharedFlaky(std::sync::Arc<FlakyRecord>);

impl contracts::history::Record for SharedFlaky {
    fn turn(&self, t: &contracts::history::Turn) -> Result<(), contracts::history::HistoryError> {
        self.0.turn(t)
    }
    fn title(&self, t: &str) -> Result<(), contracts::history::HistoryError> {
        self.0.title(t)
    }
    fn message(&self, m: &Message) -> Result<(), contracts::history::HistoryError> {
        self.0.message(m)
    }
    fn snapshot(
        &self,
        m: &[Message],
        p: &[usize],
        n: usize,
    ) -> Result<(), contracts::history::HistoryError> {
        self.0.snapshot(m, p, n)
    }
    fn end_task(
        &self,
        id: u64,
        s: &str,
        a: &str,
        at: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        self.0.end_task(id, s, a, at)
    }
}

#[test]
fn wal_message_failure_recovers_via_snapshot_and_refuses_end_task_when_recovery_fails() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);

    // Case 1: incremental message fails (ENOSPC), recovery snapshot succeeds -> TaskEnd commits.
    let rec_ok = Arc::new(FlakyRecord {
        fail_messages: AtomicBool::new(true),
        fail_snapshots: AtomicBool::new(false),
        snapshots: Default::default(),
        ended: Default::default(),
    });
    let mut seat1 = shared.seat(shared.history.start(), None).unwrap();
    seat1.record = Box::new(SharedFlaky(Arc::clone(&rec_ok)));
    let chat1 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat1,
        Models {
            chat: &chat1,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| rig.task("recover me"),
    );
    assert_eq!(
        *rec_ok.snapshots.lock().unwrap(),
        1,
        "must recover via snapshot"
    );
    assert_eq!(
        *rec_ok.ended.lock().unwrap(),
        [1],
        "TaskEnd allowed after snapshot"
    );

    // Case 2: incremental message fails AND recovery snapshot fails -> TaskEnd MUST NOT commit.
    let rec_fail = Arc::new(FlakyRecord {
        fail_messages: AtomicBool::new(true),
        fail_snapshots: AtomicBool::new(true),
        snapshots: Default::default(),
        ended: Default::default(),
    });
    let mut seat2 = shared.seat(shared.history.start(), None).unwrap();
    seat2.record = Box::new(SharedFlaky(Arc::clone(&rec_fail)));
    let chat2 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat2,
        Models {
            chat: &chat2,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| rig.task("still full"),
    );
    assert!(
        rec_fail.ended.lock().unwrap().is_empty(),
        "must NEVER commit TaskEnd over lost messages when recovery snapshot fails"
    );
}

struct StepFailRecord {
    fail_step_end_times: std::sync::atomic::AtomicUsize,
    fail_checkpoint_times: std::sync::atomic::AtomicUsize,
    recorded_step_ends: std::sync::Mutex<Vec<(u64, String, bool)>>,
    recorded_checkpoints: std::sync::Mutex<Vec<(String, usize)>>,
    ended: std::sync::Mutex<Vec<u64>>,
}

impl contracts::history::Record for StepFailRecord {
    fn turn(&self, _: &contracts::history::Turn) -> Result<(), contracts::history::HistoryError> {
        Ok(())
    }
    fn title(&self, _: &str) -> Result<(), contracts::history::HistoryError> {
        Ok(())
    }
    fn checkpoint(&self, goal: &str, at: usize) -> Result<(), contracts::history::HistoryError> {
        use std::sync::atomic::Ordering;
        if self.fail_checkpoint_times.load(Ordering::SeqCst) > 0 {
            self.fail_checkpoint_times.fetch_sub(1, Ordering::SeqCst);
            return Err(contracts::history::HistoryError::Write(
                "ENOSPC checkpoint".into(),
            ));
        }
        crate::sync::lock(&self.recorded_checkpoints).push((goal.to_string(), at));
        Ok(())
    }
    fn step_end(
        &self,
        task_id: u64,
        call_id: &str,
        _: u64,
        failed: bool,
    ) -> Result<(), contracts::history::HistoryError> {
        use std::sync::atomic::Ordering;
        if self.fail_step_end_times.load(Ordering::SeqCst) > 0 {
            self.fail_step_end_times.fetch_sub(1, Ordering::SeqCst);
            return Err(contracts::history::HistoryError::Write(
                "ENOSPC step_end".into(),
            ));
        }
        crate::sync::lock(&self.recorded_step_ends).push((task_id, call_id.to_string(), failed));
        Ok(())
    }
    fn snapshot_with(
        &self,
        _: &[Message],
        _: &[usize],
        _: usize,
        _: contracts::history::SnapshotKind,
        _: Option<usize>,
        _: Option<usize>,
    ) -> Result<(), contracts::history::HistoryError> {
        Ok(())
    }
    fn end_task(
        &self,
        task_id: u64,
        _: &str,
        _: &str,
        _: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        crate::sync::lock(&self.ended).push(task_id);
        Ok(())
    }
}

struct SharedStep(std::sync::Arc<StepFailRecord>);

impl contracts::history::Record for SharedStep {
    fn turn(&self, t: &contracts::history::Turn) -> Result<(), contracts::history::HistoryError> {
        self.0.turn(t)
    }
    fn title(&self, t: &str) -> Result<(), contracts::history::HistoryError> {
        self.0.title(t)
    }
    fn checkpoint(&self, g: &str, a: usize) -> Result<(), contracts::history::HistoryError> {
        self.0.checkpoint(g, a)
    }
    fn step_end(
        &self,
        tid: u64,
        cid: &str,
        ms: u64,
        f: bool,
    ) -> Result<(), contracts::history::HistoryError> {
        self.0.step_end(tid, cid, ms, f)
    }
    fn snapshot_with(
        &self,
        m: &[Message],
        p: &[usize],
        n: usize,
        k: contracts::history::SnapshotKind,
        u: Option<usize>,
        ni: Option<usize>,
    ) -> Result<(), contracts::history::HistoryError> {
        self.0.snapshot_with(m, p, n, k, u, ni)
    }
    fn end_task(
        &self,
        tid: u64,
        s: &str,
        a: &str,
        at: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        self.0.end_task(tid, s, a, at)
    }
}

#[test]
fn step_end_and_checkpoint_failures_replay_before_task_end_or_refuse_commit() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::chat::{Completion, Ending, ToolCall, Usage};
    use contracts::history::History as _;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    let call_then_done = || {
        vec![
            Completion {
                text: None,
                thought: None,
                calls: vec![ToolCall {
                    id: "call-1".into(),
                    name: "apply_patch".into(),
                    arguments: serde_json::json!({"patch": "invalid"}),
                }],
                usage: Usage::default(),
                ending: Ending::Whole,
                carried: vec![],
                refusal: None,
            },
            Completion {
                text: Some("done".into()),
                thought: None,
                calls: vec![],
                usage: Usage::default(),
                ending: Ending::Whole,
                carried: vec![],
                refusal: None,
            },
        ]
    };
    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);

    // Case 1: transient failure on both Checkpoint and failed-tool StepEnd -> replayed before
    // TaskEnd, preserving `failed = true`!
    let rec_recover = Arc::new(StepFailRecord {
        fail_step_end_times: AtomicUsize::new(1),
        fail_checkpoint_times: AtomicUsize::new(1),
        recorded_step_ends: Default::default(),
        recorded_checkpoints: Default::default(),
        ended: Default::default(),
    });
    let mut seat1 = shared.seat(shared.history.start(), None).unwrap();
    seat1.record = Box::new(SharedStep(Arc::clone(&rec_recover)));
    let chat1 = ScriptedChat::new(call_then_done());
    assemble(
        &shared,
        seat1,
        Models {
            chat: &chat1,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| rig.task("run failing tool"),
    );
    assert_eq!(rec_recover.recorded_checkpoints.lock().unwrap().len(), 1);
    assert_eq!(
        *rec_recover.recorded_step_ends.lock().unwrap(),
        [(1, "call-1".to_string(), true)],
        "failed tool StepEnd must be replayed with failed=true before TaskEnd"
    );
    assert_eq!(*rec_recover.ended.lock().unwrap(), [1]);

    // Case 2: permanent failure on StepEnd -> TaskEnd MUST NOT be committed.
    let rec_unrecoverable = Arc::new(StepFailRecord {
        fail_step_end_times: AtomicUsize::new(10),
        fail_checkpoint_times: AtomicUsize::new(0),
        recorded_step_ends: Default::default(),
        recorded_checkpoints: Default::default(),
        ended: Default::default(),
    });
    let mut seat2 = shared.seat(shared.history.start(), None).unwrap();
    seat2.record = Box::new(SharedStep(Arc::clone(&rec_unrecoverable)));
    let chat2 = ScriptedChat::new(call_then_done());
    assemble(
        &shared,
        seat2,
        Models {
            chat: &chat2,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| rig.task("unrecoverable step"),
    );
    assert!(
        rec_unrecoverable.ended.lock().unwrap().is_empty(),
        "TaskEnd must NEVER commit when StepEnd replay fails"
    );
}

fn build_trim_compacted_conv() -> (agent::conversation::Conversation, usize) {
    use agent::conversation::Conversation;
    use agent::history::{Choice, Limits, Pipeline, Strategy as _, Teller, Told, Way};
    use contracts::chat::{Message, ToolCall};

    struct Silent;
    impl Teller for Silent {
        fn tell(&self, _: &[Message]) -> Told {
            Told::Nothing
        }
    }

    let mut messages = vec![
        Message::System("rules".into()),
        Message::User("task one".into()),
    ];
    for i in 0..5 {
        let id = format!("c{i}");
        messages.push(Message::Assistant {
            text: None,
            calls: vec![ToolCall {
                id: id.clone(),
                name: "echo".into(),
                arguments: serde_json::json!({"arg": i}),
            }],
            carried: vec![],
        });
        messages.push(Message::ToolResult {
            id,
            content: "output-chunk-".repeat(250),
            seen: vec![],
            failed: false,
        });
    }
    messages.push(Message::Assistant {
        text: Some("task one done".into()),
        calls: vec![],
        carried: vec![],
    });
    let task2_place = messages.len();
    messages.push(Message::User("task two".into()));
    messages.push(Message::Assistant {
        text: Some("task two done".into()),
        calls: vec![],
        carried: vec![],
    });
    let mut conv = Conversation::of(messages, "");
    let pipe = Pipeline::default().choosing(Box::new(|| Choice {
        way: Way::Trim,
        ..Choice::default()
    }));
    let _ = pipe.prepare(
        &mut conv,
        Limits {
            ceiling: 4_000,
            limit: 50_000,
        },
        1.0,
        &Silent,
    );
    (conv, task2_place)
}

#[test]
fn real_trim_compaction_persists_non_decreasing_places_rewinds_and_syncs() {
    use agent::conversation::snapshot_meta;
    use contracts::history::{History as _, SnapshotKind};
    use session::{Sessions, SyncOutcome};

    let (conv, task2_place) = build_trim_compacted_conv();
    let (mem_places, mem_next) = conv.places();
    let (upto, note_index) = snapshot_meta(&conv);
    assert!(
        mem_places.windows(2).any(|w| w[0] == w[1]),
        "real Trim compaction must exercise equal adjacent places: {mem_places:?}"
    );
    assert!(note_index.is_some());

    // Persist through real `Sessions` WAL and reload.
    let dir_a = crate::testing::Scratch::new();
    let dir_b = crate::testing::Scratch::new();
    let (sa, sb) = (
        Sessions {
            dir: dir_a.path().to_path_buf(),
        },
        Sessions {
            dir: dir_b.path().to_path_buf(),
        },
    );
    let s = sa.start();
    let w = sa.hold(&s).unwrap();
    w.begin_task(1, "task one", "claude", 10).unwrap();
    w.checkpoint("task one", 0).unwrap();
    w.end_task(1, "done", "task one done", 20).unwrap();
    w.begin_task(2, "task two", "claude", 30).unwrap();
    w.checkpoint("task two", task2_place).unwrap();
    w.snapshot_with(
        conv.messages(),
        &mem_places,
        mem_next,
        SnapshotKind::Replace,
        upto,
        note_index,
    )
    .unwrap();
    w.end_task(2, "done", "task two done", 40).unwrap();
    drop(w);

    let loaded = sa.load(&s.id).unwrap();
    assert_eq!(
        loaded.conversation_places, mem_places,
        "WAL replay must preserve non-decreasing compaction places verbatim"
    );
    assert_eq!(loaded.conversation_next_place, mem_next);
    assert_eq!(loaded.checkpoints.len(), 2);

    // Export and apply delta into peer store `sb` (verifies `sync/hash.rs` accepts it too).
    let delta = sa.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        sb.apply_delta(&delta).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    assert_eq!(sb.load(&s.id).unwrap().conversation_places, mem_places);

    // Rewind to Task 2 boundary on real WAL and verify exact boundary cut.
    let (_, w2) = sa.hold_loaded(&s.id).unwrap();
    w2.rewound(task2_place).unwrap();
    drop(w2);
    let rewound = sa.load(&s.id).unwrap();
    assert!(
        rewound
            .conversation
            .iter()
            .all(|m| !matches!(m, Message::User(t) if t == "task two")),
        "rewind must drop task two messages"
    );
    assert!(
        rewound
            .conversation
            .iter()
            .any(|m| matches!(m, Message::Assistant { text: Some(t), .. } if t == "task one done")),
        "rewind must keep task one's final answer intact"
    );
}

/// Fault-injecting wrapper delegating all non-injected calls directly to a REAL `Sessions` WAL.
struct FaultingRealWal {
    inner: Box<dyn contracts::history::Record>,
    fail_begin: std::sync::atomic::AtomicUsize,
    fail_step_start: std::sync::atomic::AtomicUsize,
    fail_rewound: std::sync::atomic::AtomicUsize,
}

impl FaultingRealWal {
    fn trip(
        counter: &std::sync::atomic::AtomicUsize,
        what: &str,
    ) -> Result<(), contracts::history::HistoryError> {
        use std::sync::atomic::Ordering;
        if counter.load(Ordering::SeqCst) > 0 {
            counter.fetch_sub(1, Ordering::SeqCst);
            return Err(contracts::history::HistoryError::Write(format!(
                "injected ENOSPC on {what}"
            )));
        }
        Ok(())
    }
}

impl contracts::history::Record for FaultingRealWal {
    fn turn(&self, t: &contracts::history::Turn) -> Result<(), contracts::history::HistoryError> {
        self.inner.turn(t)
    }
    fn title(&self, t: &str) -> Result<(), contracts::history::HistoryError> {
        self.inner.title(t)
    }
    fn begin_task(
        &self,
        id: u64,
        g: &str,
        m: &str,
        at: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        Self::trip(&self.fail_begin, "begin_task")?;
        self.inner.begin_task(id, g, m, at)
    }
    fn step_start(
        &self,
        id: u64,
        cid: &str,
        s: &contracts::history::Step,
    ) -> Result<(), contracts::history::HistoryError> {
        Self::trip(&self.fail_step_start, "step_start")?;
        self.inner.step_start(id, cid, s)
    }
    fn step_end(
        &self,
        id: u64,
        cid: &str,
        ms: u64,
        f: bool,
    ) -> Result<(), contracts::history::HistoryError> {
        self.inner.step_end(id, cid, ms, f)
    }
    fn end_task(
        &self,
        id: u64,
        s: &str,
        a: &str,
        at: u64,
    ) -> Result<(), contracts::history::HistoryError> {
        self.inner.end_task(id, s, a, at)
    }
    fn message(&self, m: &Message) -> Result<(), contracts::history::HistoryError> {
        self.inner.message(m)
    }
    fn snapshot(
        &self,
        m: &[Message],
        p: &[usize],
        n: usize,
    ) -> Result<(), contracts::history::HistoryError> {
        self.inner.snapshot(m, p, n)
    }
    fn snapshot_with(
        &self,
        m: &[Message],
        p: &[usize],
        n: usize,
        k: contracts::history::SnapshotKind,
        u: Option<usize>,
        ni: Option<usize>,
    ) -> Result<(), contracts::history::HistoryError> {
        self.inner.snapshot_with(m, p, n, k, u, ni)
    }
    fn checkpoint(&self, g: &str, at: usize) -> Result<(), contracts::history::HistoryError> {
        self.inner.checkpoint(g, at)
    }
    fn rewound(&self, to: usize) -> Result<(), contracts::history::HistoryError> {
        Self::trip(&self.fail_rewound, "rewound")?;
        self.inner.rewound(to)
    }
    fn configure(&self, m: &str, l: bool, w: &str) -> Result<(), contracts::history::HistoryError> {
        self.inner.configure(m, l, w)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

fn call_with_spend_replies() -> Vec<Completion> {
    use contracts::chat::{Ending, ToolCall, Usage};
    vec![
        Completion {
            text: None,
            thought: None,
            calls: vec![ToolCall {
                id: "c1".into(),
                name: "apply_patch".into(),
                arguments: serde_json::json!({"patch": "bad"}),
            }],
            usage: Usage {
                input_tokens: 120,
                output_tokens: 45,
                cost: 0.012,
                ..Usage::default()
            },
            ending: Ending::Whole,
            carried: vec![],
            refusal: None,
        },
        Completion {
            text: Some("done".into()),
            thought: None,
            calls: vec![],
            usage: Usage {
                input_tokens: 80,
                output_tokens: 20,
                cost: 0.008,
                ..Usage::default()
            },
            ending: Ending::Whole,
            carried: vec![],
            refusal: None,
        },
    ]
}

fn run_faulted_session(
    fail_begin: usize,
    fail_step_start: usize,
    fail_rewound: usize,
    replies: Vec<Completion>,
    work: impl FnOnce(&mut Rig) -> i32,
) -> contracts::history::Session {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;
    use std::sync::atomic::AtomicUsize;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let mut seat = shared.seat(shared.history.start(), None).unwrap();
    let id = seat.session.id.clone();
    seat.record = Box::new(FaultingRealWal {
        inner: seat.record,
        fail_begin: AtomicUsize::new(fail_begin),
        fail_step_start: AtomicUsize::new(fail_step_start),
        fail_rewound: AtomicUsize::new(fail_rewound),
    });
    let chat = ScriptedChat::new(replies);
    assemble(
        &shared,
        seat,
        Models {
            chat: &chat,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        work,
    );
    shared.history.load(&id).unwrap()
}

#[test]
fn real_sessions_transient_step_start_task_begin_and_rewind_failures_recover_cleanly() {
    // Case A: `StepStart` fails once on real WAL while `StepEnd(failed=true)` succeeds.
    let loaded_a = run_faulted_session(0, 1, 0, call_with_spend_replies(), |rig| {
        rig.task("step start fails")
    });
    assert_eq!(loaded_a.turns.len(), 1);
    let patch_step = loaded_a.turns[0]
        .steps
        .iter()
        .find(|s| s.what == "apply_patch")
        .expect("apply_patch step must be recovered on real WAL");
    assert!(
        patch_step.failed,
        "failed tool status must survive StepStart failure + StepEnd success"
    );

    // Case B: `TaskBegin` fails once on real WAL -> steps & model spend must still recover.
    let loaded_b = run_faulted_session(1, 0, 0, call_with_spend_replies(), |rig| {
        rig.task("begin fails")
    });
    assert_eq!(loaded_b.turns.len(), 1);
    let total_in: u64 = loaded_b.turns[0]
        .steps
        .iter()
        .map(|s| s.spent.input_tokens)
        .sum();
    assert_eq!(
        total_in, 200,
        "model turn spend must survive transient TaskBegin failure"
    );
    assert!(
        loaded_b.turns[0]
            .steps
            .iter()
            .any(|s| s.what == "apply_patch" && s.failed)
    );

    // Case C: `Rewound` fails once on real WAL, then Task 3 runs -> Task 2 dropped, Task 3 kept!
    let loaded_c = run_faulted_session(0, 0, 1, answers(3), |rig| {
        rig.task("keep one");
        rig.task("undo two");
        steps(rig, &mut picks(&[Some(0)]));
        rig.task("keep three");
        0
    });
    let active_goals: Vec<&str> = loaded_c
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active_goals,
        ["keep one", "keep three"],
        "failed Rewound must replay BEFORE Task 3 so Task 3 is never deleted"
    );
}

#[test]
fn fork_same_dir_then_rewind_and_reload_excludes_rewound_turn() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let root = shared.workspace.root().display().to_string();
    let mut initial = shared.history.start();
    initial.workspace.clone_from(&root);
    let seat = shared.seat(initial, None).unwrap();
    let orig_id = seat.session.id.clone();
    let chat = ScriptedChat::new(answers(2));
    assemble(
        &shared,
        seat,
        Models {
            chat: &chat,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("first task");
            rig.task("second task");
            0
        },
    );

    // Same-workspace fork, reload, `/rewind` Task 2, reload again -> Task 2 must stay inactive.
    let forked = shared.history.fork(&orig_id, &root).unwrap();
    let loaded_fork = shared.history.load(&forked.id).unwrap();
    let seat_fork = shared.seat(loaded_fork, None).unwrap();
    let chat_noop = ScriptedChat::new(vec![]);
    assemble(
        &shared,
        seat_fork,
        Models {
            chat: &chat_noop,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            steps(rig, &mut picks(&[Some(0)]));
            0
        },
    );

    let reloaded = shared.history.load(&forked.id).unwrap();
    let active_goals: Vec<&str> = reloaded
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active_goals,
        ["first task"],
        "rewound task in a same-workspace fork must stay excluded after reload (P2-D)"
    );
}

#[test]
fn legacy_session_rewind_keeps_prior_turns_active() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let scratch_a = Scratch::new();
    let (shared_a, _) = setup(&scratch_a, crate::modes::built("bypass"), true);
    let root_a = shared_a.workspace.root().display().to_string();
    let legacy_id = "1700000000-0182";
    std::fs::create_dir_all(&shared_a.history.dir).unwrap();
    let legacy = format!(
        "{{\"type\":\"session\",\"id\":\"{legacy_id}\",\"created\":10,\"workspace\":{}}}\n\
         {{\"type\":\"turn\",\"goal\":\"legacy one\",\"answer\":\"a1\",\"status\":\"done\",\"at\":11}}\n\
         {{\"type\":\"turn\",\"goal\":\"legacy two\",\"answer\":\"a2\",\"status\":\"done\",\"at\":12}}\n",
        serde_json::to_string(&root_a).unwrap()
    );
    std::fs::write(
        shared_a.history.dir.join(format!("{legacy_id}.jsonl")),
        legacy,
    )
    .unwrap();
    let seat_leg = shared_a
        .seat(shared_a.history.load(legacy_id).unwrap(), None)
        .unwrap();
    let chat_leg = ScriptedChat::new(answers(1));
    assemble(
        &shared_a,
        seat_leg,
        Models {
            chat: &chat_leg,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("new task");
            steps(rig, &mut picks(&[Some(0)]));
            0
        },
    );
    let reloaded_leg = shared_a.history.load(legacy_id).unwrap();
    let leg_active: Vec<&str> = reloaded_leg
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        leg_active,
        ["legacy one", "legacy two"],
        "rewinding first new task on 0.18.0 session must keep prior legacy turns active (P2-3)"
    );
}

#[test]
fn cross_workspace_crash_resume_preserves_partial_answer_and_rewind() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let (scratch_a, scratch_b) = (Scratch::new(), Scratch::new());
    let (shared_a, _) = setup(&scratch_a, crate::modes::built("bypass"), true);
    let root_a = shared_a.workspace.root().display().to_string();
    let mut shared_b = setup(&scratch_b, crate::modes::built("bypass"), true).0;
    shared_b.history = session::Sessions {
        dir: shared_a.history.dir.clone(),
    };
    let mut s = shared_a.history.start();
    s.workspace.clone_from(&root_a);
    let crash_id = s.id.clone();
    let w = shared_a.history.hold(&s).unwrap();
    w.begin_task(1, "crashed in A", "claude", 10).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("crashed in A".into())).unwrap();
    w.message(&Message::Assistant {
        text: Some("partial answer from A".into()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    drop(w);

    let seat_b = shared_b
        .seat(shared_a.history.load(&crash_id).unwrap(), None)
        .unwrap();
    let chat_b = ScriptedChat::new(answers(1));
    assemble(
        &shared_b,
        seat_b,
        Models {
            chat: &chat_b,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("task in B");
            steps(rig, &mut picks(&[Some(0)]));
            0
        },
    );
    let reloaded_b = shared_a.history.load(&crash_id).unwrap();
    assert_eq!(reloaded_b.turns[0].status, "interrupted");
    assert_eq!(
        reloaded_b.turns[0].answer, "partial answer from A",
        "cross-workspace resume after crash must preserve prior task's partial answer (P3 #3)"
    );
    let b_active: Vec<&str> = reloaded_b
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        b_active,
        ["crashed in A"],
        "rewinding first task in workspace B must keep prior workspace A turn active (P2-3)"
    );
}

#[test]
fn second_resume_rewind_to_start_on_legacy_session_reinjects_previous_session() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let root = shared.workspace.root().display().to_string();
    let id = "1700000000-0183";
    std::fs::create_dir_all(&shared.history.dir).unwrap();
    let legacy = format!(
        "{{\"type\":\"session\",\"id\":\"{id}\",\"created\":10,\"workspace\":{}}}\n\
         {{\"type\":\"turn\",\"goal\":\"legacy alpha\",\"answer\":\"done alpha\",\"status\":\"done\",\"at\":11}}\n",
        serde_json::to_string(&root).unwrap()
    );
    std::fs::write(shared.history.dir.join(format!("{id}.jsonl")), legacy).unwrap();

    // Resume 1: run one task so a WAL conversation now exists on disk.
    let seat1 = shared.seat(shared.history.load(id).unwrap(), None).unwrap();
    let chat1 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat1,
        Models {
            chat: &chat1,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| rig.task("first wal task"),
    );

    // Resume 2: conversation exists on load (so initial context omits `<previous_session>`), then
    // `/rewind` clears conversation back to `None` and user runs a fresh task -> model must hear
    // `<previous_session>` containing `"legacy alpha"` (Round 5 P3 #1).
    let seat2 = shared.seat(shared.history.load(id).unwrap(), None).unwrap();
    let chat2 = ScriptedChat::new(answers(1));
    let mut prompt_text = String::new();
    assemble(
        &shared,
        seat2,
        Models {
            chat: &chat2,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            steps(rig, &mut picks(&[Some(0)]));
            rig.task("replacement task");
            prompt_text = rig
                .conversation
                .as_ref()
                .unwrap()
                .messages()
                .iter()
                .filter_map(|m| match m {
                    Message::User(t) | Message::System(t) => Some(t.as_str()),
                    Message::Assistant { .. }
                    | Message::ToolResult { .. }
                    | Message::Image { .. } => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            0
        },
    );
    assert!(
        prompt_text.contains("<previous_session") && prompt_text.contains("legacy alpha"),
        "rewinding to empty conversation on second resume must re-inject <previous_session>: {prompt_text}"
    );
}

#[test]
fn failed_rewind_to_start_does_not_mark_rewound_turn_active_after_recovery() {
    let loaded = run_faulted_session(0, 0, 1, answers(2), |rig| {
        rig.task("undo first");
        steps(rig, &mut picks(&[Some(0)]));
        rig.task("fresh second");
        0
    });
    let active: Vec<&str> = loaded
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active,
        ["fresh second"],
        "failed Rewound at to==0 must not emit empty snapshot that leaves undone turn active"
    );
}
