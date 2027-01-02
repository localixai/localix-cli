use serde_json::json;

use contracts::history::History;

use super::*;
use crate::choice::Choice;
use crate::testing::{answers, composed, users};

#[test]
fn a_mode_change_is_told_once_before_the_next_task() {
    composed(crate::modes::built("default"), true, answers(3), |rig| {
        rig.task("one");
        rig.switch(crate::modes::built("plan"));
        rig.task("two");
        rig.task("three");
        let users = users(rig);
        assert_eq!(users.len(), 4, "{users:?}");
        assert_eq!(users[0], "Goal: one");
        assert!(users[1].starts_with("<mode_change>\nThe mode is now plan: "));
        assert_eq!(users[2..], ["Goal: two", "Goal: three"]);
        0
    });
}

#[test]
fn ask_is_offered_in_a_session_only() {
    let names = |rig: &Rig| -> Vec<String> {
        rig.agent
            .tools
            .iter()
            .map(|tool| tool.spec().name)
            .collect()
    };
    // After what every session has: up to there all of them read one prompt from the cache (C4).
    composed(crate::modes::built("default"), true, vec![], |rig| {
        assert_eq!(names(rig), ["bash", "apply_patch", "agents", "jobs", "ask"]);
        0
    });
    composed(crate::modes::built("bypass"), false, vec![], |rig| {
        assert_eq!(names(rig), ["bash", "apply_patch", "agents", "jobs"]);
        0
    });
}

#[test]
fn status_shows_the_mode() {
    composed(crate::modes::built("plan"), true, vec![], |rig| {
        let status = crate::commands::repl::status(rig);
        assert!(status.contains("mode       plan\n"), "{status}");
        0
    });
}

#[test]
fn a_session_that_panics_ends_its_background_work_and_does_not_hang() {
    let begun = std::time::Instant::now();
    let unwound = std::panic::catch_unwind(|| {
        composed(crate::modes::built("bypass"), true, vec![], |_| {
            panic!("a bug in a task")
        });
    });
    assert!(unwound.is_err());
    assert!(begun.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn commands_never_see_the_key_of_the_provider_in_use() {
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    let scratch = Scratch::new();
    let (mut shared, seat) = setup(&scratch, crate::modes::built("bypass"), false);
    let provider = crate::providers::Provider::named("deepseek").unwrap();
    shared.choice = Choice::new(provider, "deepseek-flash");
    let chat = ScriptedChat::new(vec![]);
    let models = Models {
        chat: &chat,
        live: None,
        namer: None,
    };
    let output = quiet();
    assemble(&shared, seat, models, &output, &Interrupt::new(), |rig| {
        let hidden = lock(rig.hidden).clone();
        assert!(hidden.contains(&"DEEPSEEK_API_KEY".into()), "{hidden:?}");
        assert!(hidden.contains(&"OPENROUTER_API_KEY".into()), "{hidden:?}");
        0
    });
}

/// In `plan` the model's commands run in the sandbox: one reads, its write fails and the file
/// stays; in `bypass` the same command changes it. In `default` it changes it on macOS, and only
/// reads on Linux, where Landlock could keep no `.git` in the workspace from it (B3).
#[cfg(unix)]
#[test]
fn each_modes_commands_change_what_its_reach_lets_them() {
    let default_writes = cfg!(target_os = "macos");
    let modes = [
        ("bypass", true),
        ("default", default_writes),
        ("plan", false),
    ];
    for (mode, changed) in modes {
        let command = json!({"command": "cat a.txt && echo two > a.txt"});
        let mut replies = vec![crate::testing::call("c1", "bash", command)];
        replies.extend(answers(1));
        composed(crate::modes::built(mode), true, replies, |rig| {
            let root = rig.shared.workspace.root();
            std::fs::write(root.join("a.txt"), "one\n").unwrap();
            rig.task("change a");
            let results = crate::testing::results(rig);
            let report = &results[0].1;
            assert!(report.contains("one"), "{mode}: {report}");
            let now = std::fs::read_to_string(root.join("a.txt")).unwrap();
            assert_eq!(now == "two\n", changed, "{mode}: {report}");
            0
        });
    }
}

/// Only the active provider's key (and OpenRouter's) are hidden by default; another provider's
/// key stays available until switched to (`hide_for`), matching docs/tools.md.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the key must be in the process's environment, where the commands inherit it"
)]
fn a_provider_chosen_later_has_its_key_kept_from_commands_too() {
    // SAFETY: no other test reads or sets CEREBRAS_API_KEY.
    unsafe { std::env::set_var("CEREBRAS_API_KEY", "csk-test") };
    // SAFETY: no other test reads or sets LLX_TEST_DYNAMIC_KEY.
    unsafe { std::env::set_var("LLX_TEST_DYNAMIC_KEY", "dyn-test") };
    let probe = || {
        let command = json!({"command": "echo cat=${CEREBRAS_API_KEY:-none} dyn=${LLX_TEST_DYNAMIC_KEY:-none}"});
        crate::testing::call("b", "bash", command)
    };
    let mut replies = vec![probe()];
    replies.extend(answers(1));
    replies.push(probe());
    replies.extend(answers(1));
    composed(crate::modes::built("bypass"), false, replies, |rig| {
        rig.task("before");
        let cerebras = crate::providers::Provider::named("cerebras").unwrap();
        rig.hide_for(&cerebras);
        lock(rig.hidden).push("LLX_TEST_DYNAMIC_KEY".into());
        rig.task("after");
        let shown: Vec<String> = crate::testing::results(rig)
            .into_iter()
            .map(|(_, report)| report)
            .collect();
        assert!(shown[0].contains("cat=csk-test dyn=dyn-test"), "{shown:?}");
        assert!(shown[1].contains("cat=none dyn=none"), "{shown:?}");
        0
    });
}

#[test]
fn two_lanes_over_one_shared_share_the_workspace_but_keep_their_own() {
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    let scratch = Scratch::new();
    let (shared, seat) = setup(&scratch, crate::modes::built("bypass"), true);
    let other = shared.seat(shared.history.start(), None).unwrap();
    let chat = ScriptedChat::new(vec![]);
    let models = || Models {
        chat: &chat,
        live: None,
        namer: None,
    };
    let output = quiet();
    let names =
        |rig: &Rig| -> Vec<String> { rig.agent.tools.iter().map(|t| t.spec().name).collect() };
    assemble(&shared, seat, models(), &output, &Interrupt::new(), |a| {
        assemble(&shared, other, models(), &output, &Interrupt::new(), |b| {
            assert!(
                std::ptr::eq(a.shared, b.shared),
                "the lanes share one setup"
            );
            assert!(
                !std::ptr::addr_eq(a.agents, b.agents),
                "agents are a lane's own"
            );
            assert!(!std::ptr::eq(a.jobs, b.jobs));
            assert_ne!(a.session.id, b.session.id);
            assert_eq!(names(a), names(b));
            assert_eq!(names(b), ["bash", "apply_patch", "agents", "jobs", "ask"]);
            0
        })
    });
}

/// A lane's end is told once all of it ended: a monitor still running as the lane closes is
/// stopped, and what its thread tells last (the jobs left: none) comes before the lane's end, so
/// the ring keeps nothing of a lane gone.
#[test]
fn a_lanes_end_is_told_after_its_monitors_last_word() {
    use crate::test_support::{call, gated, says, served};
    use protocol::{Command, Event, ToClient, ToServer};
    use std::time::{Duration, Instant};
    let (to_chat, chat) = gated();
    let monitor = json!({"action": "monitor", "command": "sleep 30", "name": "wait"});
    to_chat.send(call("jobs", monitor)).unwrap();
    to_chat.send(says("Watching.")).unwrap();
    served(&[&chat], Some("watch"), &|| {}, |link, _| {
        type Told = [(Option<String>, Event)];
        let mut told: Vec<(Option<String>, Event)> = vec![];
        let listen = |told: &mut Vec<_>, within: Duration, done: &dyn Fn(&Told) -> bool| {
            let deadline = Instant::now() + within;
            while !done(told) && Instant::now() < deadline {
                let frame = link.frames.recv_timeout(Duration::from_millis(20));
                if let Ok(ToClient::Event { session, event, .. }) = frame {
                    told.push((session, event));
                }
            }
        };
        let watching = |told: &Told| {
            told.iter()
                .any(|(_, event)| matches!(event, Event::TaskEnded(_)))
                && told
                    .iter()
                    .any(|(_, event)| matches!(event, Event::Jobs(rows) if !rows.is_empty()))
        };
        listen(&mut told, Duration::from_secs(10), &watching);
        let lane = told
            .iter()
            .find(|(_, event)| matches!(event, Event::TaskEnded(_)))
            .and_then(|(session, _)| session.clone())
            .unwrap();
        let session = lane.clone();
        let command = Command::Close { session };
        link.to_server
            .send(ToServer::Call { id: 1, command })
            .unwrap();
        // Until the lane's end, then a moment more for anything told after it.
        let ended = |told: &Told| {
            told.iter()
                .any(|(_, event)| matches!(event, Event::LaneEnded))
        };
        listen(&mut told, Duration::from_secs(10), &ended);
        listen(&mut told, Duration::from_millis(500), &|_| false);
        let of_lane = |is: &dyn Fn(&Event) -> bool| {
            told.iter()
                .rposition(|(session, event)| session.as_deref() == Some(&lane) && is(event))
        };
        let (jobs_at, ended_at) = (
            of_lane(&|event| matches!(event, Event::Jobs(_))),
            of_lane(&|event| matches!(event, Event::LaneEnded)),
        );
        assert!(
            ended_at.is_some() && jobs_at < ended_at,
            "the lane's jobs were told after its end: {told:#?}"
        );
        let last_jobs = jobs_at.map(|at| &told[at].1);
        assert!(
            matches!(last_jobs, Some(Event::Jobs(rows)) if rows.is_empty()),
            "{last_jobs:?}"
        );
    });
}

#[test]
fn wal_resume_persists_mode_switch_before_first_task_and_notifies_mode_change() {
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::chat::Message;
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, seat) = setup(&scratch, crate::modes::built("default"), true);
    let id = seat.session.id.clone();
    let chat = ScriptedChat::new(answers(1));
    let models = Models {
        chat: &chat,
        live: None,
        namer: None,
    };
    assemble(&shared, seat, models, &quiet(), &Interrupt::new(), |rig| {
        rig.switch(crate::modes::built("plan"));
        rig.task("inspect");
        0
    });
    let saved = shared.history.load(&id).unwrap();
    assert!(matches!(
        saved.conversation.first(),
        Some(Message::System(_))
    ));
    assert_eq!(saved.mode, "plan");

    let (shared2, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let seat2 = shared2.seat(saved, None).unwrap();
    let chat2 = ScriptedChat::new(answers(1));
    let models2 = Models {
        chat: &chat2,
        live: None,
        namer: None,
    };
    assemble(
        &shared2,
        seat2,
        models2,
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("now edit");
            let msgs = rig.conversation.as_ref().unwrap().messages();
            assert!(
                msgs.iter()
                    .any(|m| matches!(m, Message::User(t) if t.contains("bypass"))),
                "mode change notice missing on resume: {msgs:?}"
            );
            0
        },
    );
}

#[test]
fn wal_resume_persists_synthetic_tool_result_in_place_and_resets_across_workspaces() {
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::chat::{Message, ToolCall};
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let mut crashed = shared.history.start();
    crashed.workspace = shared.workspace.root().display().to_string();
    let writer = shared.history.hold(&crashed).unwrap();
    writer.begin_task(1, "run tool", "m", 10).unwrap();
    writer.message(&Message::System("rules".into())).unwrap();
    writer
        .message(&Message::User("Goal: run tool".into()))
        .unwrap();
    writer
        .message(&Message::Assistant {
            text: None,
            calls: vec![ToolCall {
                id: "call_1".into(),
                name: "bash".into(),
                arguments: json!({"command": "echo hi"}),
            }],
            carried: vec![],
        })
        .unwrap();
    drop(writer);
    let loaded = shared.history.load(&crashed.id).unwrap();
    let seat3 = shared.seat(loaded, None).unwrap();
    let chat3 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat3,
        Models {
            chat: &chat3,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("continue");
            0
        },
    );
    let after_first_resume = shared.history.load(&crashed.id).unwrap();
    let call_idx = after_first_resume
        .conversation
        .iter()
        .position(|m| matches!(m, Message::Assistant { calls, .. } if calls.len() == 1))
        .unwrap();
    assert!(matches!(
        after_first_resume.conversation.get(call_idx + 1),
        Some(Message::ToolResult { id, .. }) if id == "call_1"
    ));

    let mut other_ws = after_first_resume;
    other_ws.workspace = "/some/other/workspace".into();
    let seat4 = shared.seat(other_ws, None).unwrap();
    let chat4 = ScriptedChat::new(answers(1));
    assemble(
        &shared,
        seat4,
        Models {
            chat: &chat4,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            rig.task("fresh here");
            0
        },
    );
    let reloaded_ws = shared.history.load(&crashed.id).unwrap();
    let system_count = reloaded_ws
        .conversation
        .iter()
        .filter(|m| matches!(m, Message::System(_)))
        .count();
    assert_eq!(system_count, 1);
}

#[test]
fn cross_workspace_resume_a_to_b_and_back_to_a_tracks_conversation_workspace() {
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::chat::Message;
    use contracts::history::History as _;

    let (scratch_a, scratch_b) = (Scratch::new(), Scratch::new());
    let (shared_a, _) = setup(&scratch_a, crate::modes::built("bypass"), true);
    let mut shared_b = setup(&scratch_b, crate::modes::built("bypass"), true).0;
    shared_b.history = session::Sessions {
        dir: shared_a.history.dir.clone(),
    };
    let dir_a = shared_a.workspace.root().display().to_string();
    let dir_b = shared_b.workspace.root().display().to_string();
    let mut initial = shared_a.history.start();
    initial.workspace.clone_from(&dir_a);
    let seat_a = shared_a.seat(initial, None).unwrap();
    let id = seat_a.session.id.clone();

    let run_one = |shared: &Shared, seat, goal: &str, expect_none: bool| -> String {
        let chat = ScriptedChat::new(answers(1));
        let mut prompt_text = String::new();
        let models = Models {
            chat: &chat,
            live: None,
            namer: None,
        };
        assemble(shared, seat, models, &quiet(), &Interrupt::new(), |rig| {
            if expect_none {
                assert!(rig.conversation.is_none(), "stale workspace conversation");
            }
            rig.task(goal);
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
        });
        prompt_text
    };

    run_one(&shared_a, seat_a, "task in A", false);
    let after_a1 = shared_a.history.load(&id).unwrap();
    assert_eq!(
        (&after_a1.workspace, after_a1.conversation_place()),
        (&dir_a, dir_a.as_str())
    );

    let mut seat_b = shared_b.seat(after_a1, None).unwrap();
    seat_b.context = shared_b
        .fresh
        .resumed(&seat_b.session, shared_b.workspace.root());
    run_one(&shared_b, seat_b, "task in B", true);
    let after_b = shared_a.history.load(&id).unwrap();
    assert_eq!(
        after_b.workspace, dir_a,
        "header retains original workspace"
    );
    assert_eq!(after_b.conversation_place(), dir_b);

    // Resume back in workspace A: must NOT restore B's conversation (whose place is B != A).
    let mut seat_a2 = shared_a.seat(after_b, None).unwrap();
    seat_a2.context = shared_a
        .fresh
        .resumed(&seat_a2.session, shared_a.workspace.root());
    let prompt_text = run_one(&shared_a, seat_a2, "back in A", true);
    assert!(
        prompt_text.contains(&dir_b) && prompt_text.contains("not in this workspace"),
        "summary must note earlier tasks ran in B, not A: {prompt_text}"
    );
    assert!(
        prompt_text.contains("task in B") && !prompt_text.contains("Goal: task in B"),
        "summary mentions B's turn without restoring B's conversation: {prompt_text}"
    );
    assert_eq!(
        shared_a.history.load(&id).unwrap().conversation_place(),
        dir_a
    );
}

/// Recording chat that captures every request's conversation slice for exact prompt assertions.
struct CaptureChat {
    replies: Mutex<Vec<contracts::chat::Completion>>,
    seen: Mutex<Vec<Vec<contracts::chat::Message>>>,
}

impl CaptureChat {
    fn new(mut replies: Vec<contracts::chat::Completion>) -> Self {
        replies.reverse();
        Self {
            replies: Mutex::new(replies),
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl contracts::chat::Chat for CaptureChat {
    fn complete(
        &self,
        request: contracts::chat::Request,
    ) -> Result<contracts::chat::Completion, contracts::chat::ChatError> {
        lock(&self.seen).push(request.conversation.to_vec());
        Ok(lock(&self.replies).pop().expect("reply"))
    }
}

fn seed_crashed_parallel_batch(shared: &Shared) -> String {
    use contracts::chat::{Message, ToolCall};
    use contracts::history::History as _;

    let root = shared.workspace.root().display().to_string();
    let mut initial = shared.history.start();
    initial.workspace.clone_from(&root);
    let id = initial.id.clone();
    let w = shared.history.hold(&initial).unwrap();
    w.begin_task(1, "run batch", "test-model", 10).unwrap();
    w.checkpoint("run batch", 0).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("run batch".into())).unwrap();
    w.message(&Message::Assistant {
        text: None,
        calls: vec![
            ToolCall {
                id: "c1".into(),
                name: "bash".into(),
                arguments: serde_json::json!({"command": "sleep 1"}),
            },
            ToolCall {
                id: "c2".into(),
                name: "bash".into(),
                arguments: serde_json::json!({"command": "echo fast"}),
            },
        ],
        carried: vec![],
    })
    .unwrap();
    w.message(&Message::ToolResult {
        id: "c2".into(),
        content: "fast".into(),
        seen: vec![],
        failed: false,
    })
    .unwrap();
    drop(w);
    id
}

#[test]
fn parallel_batch_crash_two_resumes_never_duplicate_tool_result_and_rewind_stays_exact() {
    use crate::testing::{Scratch, quiet, setup};
    use contracts::chat::Message;
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let id = seed_crashed_parallel_batch(&shared);

    // First resume: repairs `[c1(synthetic), c2]` and writes a `Replace` snapshot before Task 2.
    let loaded1 = shared.history.load(&id).unwrap();
    let seat1 = shared.seat(loaded1, None).unwrap();
    let chat1 = CaptureChat::new(answers(1));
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
        |rig| rig.task("follow up one"),
    );

    // Second resume: must see EXACTLY `[c1, c2]` with ZERO duplicate `c2`!
    let loaded2 = shared.history.load(&id).unwrap();
    assert_eq!(loaded2.checkpoints.len(), 2);
    let task2_cp = loaded2.checkpoints[1].at;
    let seat2 = shared.seat(loaded2, None).unwrap();
    let chat2 = CaptureChat::new(answers(1));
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
        |rig| rig.task("follow up two"),
    );

    let req = &chat2.seen.lock().unwrap()[0];
    let results: Vec<&str> = req
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { id, .. } => Some(id.as_str()),
            Message::System(_)
            | Message::User(_)
            | Message::Assistant { .. }
            | Message::Image { .. } => None,
        })
        .collect();
    assert_eq!(
        results,
        ["c1", "c2"],
        "second resume after partial parallel batch crash must send exactly one result per call"
    );

    // P2-D Case 2: rewinding back to Task 2's checkpoint must exclude Task 2 and Task 3.
    let (_, writer) = shared.history.hold_loaded(&id).unwrap();
    writer.rewound(task2_cp).unwrap();
    drop(writer);
    let after_rewind = shared.history.load(&id).unwrap();
    let active_goals: Vec<&str> = after_rewind
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active_goals,
        ["run batch"],
        "rewinding to Task 2 checkpoint after synthetic restore must drop Task 2 and Task 3"
    );
}

struct FailFirstReplace {
    inner: Box<dyn contracts::history::Record>,
    fail_replace: std::sync::atomic::AtomicBool,
}

impl contracts::history::Record for FailFirstReplace {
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
        self.inner.begin_task(id, g, m, at)
    }
    fn step_start(
        &self,
        id: u64,
        cid: &str,
        s: &contracts::history::Step,
    ) -> Result<(), contracts::history::HistoryError> {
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
    fn message(
        &self,
        m: &contracts::chat::Message,
    ) -> Result<(), contracts::history::HistoryError> {
        self.inner.message(m)
    }
    fn snapshot_with(
        &self,
        m: &[contracts::chat::Message],
        p: &[usize],
        n: usize,
        k: contracts::history::SnapshotKind,
        u: Option<usize>,
        ni: Option<usize>,
    ) -> Result<(), contracts::history::HistoryError> {
        use std::sync::atomic::Ordering;
        if k == contracts::history::SnapshotKind::Replace
            && self.fail_replace.swap(false, Ordering::SeqCst)
        {
            return Err(contracts::history::HistoryError::Write(
                "injected ENOSPC on pre-task Replace".into(),
            ));
        }
        self.inner.snapshot_with(m, p, n, k, u, ni)
    }
    fn checkpoint(&self, g: &str, at: usize) -> Result<(), contracts::history::HistoryError> {
        self.inner.checkpoint(g, at)
    }
    fn rewound(&self, to: usize) -> Result<(), contracts::history::HistoryError> {
        self.inner.rewound(to)
    }
    fn configure(&self, m: &str, l: bool, w: &str) -> Result<(), contracts::history::HistoryError> {
        self.inner.configure(m, l, w)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

#[test]
fn failed_replace_snapshot_before_task_begin_recovers_and_rewinds_cleanly() {
    use crate::testing::{Scratch, quiet, setup};
    use contracts::history::History as _;
    use std::sync::atomic::AtomicBool;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let id = seed_crashed_parallel_batch(&shared);

    // Pre-task `Replace` snapshot fails once -> `recover_wal` must write pre-task prefix Replace
    // BEFORE deferred `TaskBegin`, so `/rewind` to Task 2 still excludes Task 2 (P3 #2).
    let loaded = shared.history.load(&id).unwrap();
    let mut seat = shared.seat(loaded, None).unwrap();
    seat.record = Box::new(FailFirstReplace {
        inner: seat.record,
        fail_replace: AtomicBool::new(true),
    });
    let chat = CaptureChat::new(answers(1));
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
        |rig| rig.task("follow up after failed replace"),
    );

    let after = shared.history.load(&id).unwrap();
    assert_eq!(after.checkpoints.len(), 2);
    let task2_cp = after.checkpoints[1].at;
    let (_, writer) = shared.history.hold_loaded(&id).unwrap();
    writer.rewound(task2_cp).unwrap();
    drop(writer);

    let rewound = shared.history.load(&id).unwrap();
    let active: Vec<&str> = rewound
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active,
        ["run batch"],
        "Task 2 must be excluded by /rewind even when its pre-task Replace snapshot initially failed"
    );
}
