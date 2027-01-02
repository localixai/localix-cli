use std::fs::File;

use contracts::history::{HistoryError, Session, Spent, Step, Turn};

use super::*;

/// A directory of its own for one test, by process and name, removed when the test ends
/// however it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "llx-sessions-{}-{name}-{}",
            std::process::id(),
            now()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }

    /// A store of its sessions, as the app makes one wherever it needs one.
    fn sessions(&self) -> Sessions {
        Sessions {
            dir: self.0.clone(),
        }
    }

    /// The file of session `id`, as it is on disk.
    fn file(&self, id: &str) -> String {
        std::fs::read_to_string(self.0.join(format!("{id}.jsonl"))).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn turn(goal: &str, at: u64) -> Turn {
    Turn {
        goal: goal.into(),
        answer: "Done.".into(),
        status: "done".into(),
        at,
        workspace: String::new(),
        steps: vec![],
    }
}

/// Every session with a task.
fn all(sessions: &Sessions) -> Vec<Session> {
    sessions.newest(usize::MAX, &|_| true)
}

/// A session with `id` and one task, written and let go.
fn saved(sessions: &Sessions, id: &str, at: u64) -> Session {
    let mut session = sessions.start();
    session.id = id.into();
    let record = sessions.hold(&session).unwrap();
    record.turn(&turn("a task", at)).unwrap();
    session
}

#[test]
fn a_held_session_is_written_as_it_goes_and_read_back_whole() {
    let scratch = Scratch::new("as-it-goes");
    let sessions = scratch.sessions();
    let mut session = sessions.start();
    session.workspace = "/repo".into();
    session.parent = Some("1-parent".into());
    session.name = "scout".into();
    let record = sessions.hold(&session).unwrap();
    record.turn(&turn("find the parser", 10)).unwrap();
    record.title("The parser").unwrap();
    record.turn(&turn("fix it", 20)).unwrap();
    let back = sessions.load(&session.id).unwrap();
    assert_eq!(
        (
            back.workspace.as_str(),
            back.parent.as_deref(),
            back.name.as_str()
        ),
        ("/repo", Some("1-parent"), "scout")
    );
    assert_eq!(back.title, "The parser");
    let goals: Vec<&str> = back.turns.iter().map(|t| t.goal.as_str()).collect();
    assert_eq!(goals, ["find the parser", "fix it"]);
    assert_eq!(back.updated, 20, "updated when its last task ended");
    // Each change one line, appended: the header first.
    let file = scratch.file(&session.id);
    let kinds: Vec<String> = (file.lines())
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()["type"].to_string())
        .collect();
    assert_eq!(
        kinds,
        [r#""session""#, r#""turn""#, r#""title""#, r#""turn""#]
    );
}

#[test]
fn what_names_a_session_is_read_no_further_than_its_title() {
    let scratch = Scratch::new("named");
    let sessions = scratch.sessions();
    let session = sessions.start();
    let record = sessions.hold(&session).unwrap();
    record.turn(&turn("find the parser", 10)).unwrap();
    record.turn(&turn("fix it", 20)).unwrap();
    let named = |title: &str| Named {
        title: title.into(),
        goal: "find the parser".into(),
    };
    assert_eq!(sessions.named(&session.id).unwrap(), named(""));
    record.title("The parser").unwrap();
    let titled = scratch.file(&session.id).len();
    record.turn(&turn("test it", 30)).unwrap();
    assert_eq!(sessions.named(&session.id).unwrap(), named("The parser"));
    let mut file = std::io::Cursor::new(scratch.file(&session.id));
    journal::named(&mut file).unwrap();
    assert_eq!(file.position(), titled as u64);
}

#[test]
fn a_held_session_has_no_second_writer_until_the_first_lets_go() {
    let scratch = Scratch::new("one-writer");
    let sessions = scratch.sessions();
    let session = sessions.start();
    let first = sessions.hold(&session).unwrap();
    first.turn(&turn("one", 1)).unwrap();
    // Another store, as another process makes one, is refused as this one is.
    let elsewhere = scratch.sessions();
    for store in [&sessions, &elsewhere] {
        assert_eq!(
            store.hold(&session).err(),
            Some(HistoryError::Held(session.id.clone()))
        );
    }
    drop(first);
    let again = elsewhere.hold(&session).unwrap();
    again.turn(&turn("two", 2)).unwrap();
    let back = sessions.load(&session.id).unwrap();
    assert_eq!(back.turns.len(), 2);
    assert_eq!(
        scratch
            .file(&session.id)
            .matches(r#""type":"session""#)
            .count(),
        1,
        "a session held again keeps its header"
    );
}

#[test]
fn a_session_let_go_without_a_task_leaves_no_file() {
    let scratch = Scratch::new("no-task");
    let sessions = scratch.sessions();
    let empty = sessions.start();
    let record = sessions.hold(&empty).unwrap();
    record.title("Never ran").unwrap();
    drop(record);
    assert!(!scratch.0.join(format!("{}.jsonl", empty.id)).exists());
    // A session with tasks before is kept, whether or not it ran one more.
    let kept = saved(&sessions, "1-kept", 1);
    drop(sessions.hold(&kept).unwrap());
    assert_eq!(sessions.load("1-kept").unwrap().turns.len(), 1);
}

#[test]
fn a_line_a_crash_cut_short_is_left_out_and_the_next_one_follows_it() {
    let scratch = Scratch::new("cut");
    let sessions = scratch.sessions();
    let session = saved(&sessions, "1-cut", 1);
    let path = scratch.0.join("1-cut.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    std::io::Write::write_all(&mut file, br#"{"type":"turn","goal":"cut sh"#).unwrap();
    // The crashed process has it open no more.
    drop(file);
    assert_eq!(sessions.load("1-cut").unwrap().turns.len(), 1);
    let record = sessions.hold(&session).unwrap();
    record.turn(&turn("after the crash", 2)).unwrap();
    let goals: Vec<String> = (sessions.load("1-cut").unwrap().turns)
        .into_iter()
        .map(|t| t.goal)
        .collect();
    assert_eq!(goals, ["a task", "after the crash"]);
}

#[test]
fn a_line_cut_inside_a_letter_costs_that_line_and_not_the_session() {
    let scratch = Scratch::new("cut-letter");
    let sessions = scratch.sessions();
    let session = saved(&sessions, "1-cut", 1);
    let whole = r#"{"type":"turn","goal":"mend the café"#.as_bytes();
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(scratch.0.join("1-cut.jsonl"))
        .unwrap();
    // The last letter takes two bytes, and the crash came after its first.
    std::io::Write::write_all(&mut file, &whole[..whole.len() - 1]).unwrap();
    drop(file);
    assert_eq!(sessions.load("1-cut").unwrap().turns.len(), 1);
    assert_eq!(all(&sessions).len(), 1, "it is still listed");
    // Gone on with, the cut line stands in the middle of the file.
    let record = sessions.hold(&session).unwrap();
    record.turn(&turn("after the crash", 2)).unwrap();
    let listed = all(&sessions);
    let goals: Vec<&str> = listed[0].turns.iter().map(|t| t.goal.as_str()).collect();
    assert_eq!(goals, ["a task", "after the crash"]);
}

#[test]
fn sessions_started_in_the_same_second_never_share_an_id() {
    // Agents spawned in one turn start together, and their ids key their files, their stops
    // and their answers.
    let scratch = Scratch::new("ids");
    let ids: std::collections::HashSet<String> =
        (0..2_000).map(|_| scratch.sessions().start().id).collect();
    assert_eq!(ids.len(), 2_000);
}

#[test]
fn an_id_is_told_from_a_word() {
    let scratch = Scratch::new("ids");
    let id = scratch.sessions().start().id;
    assert!(is_id(&id), "{id}");
    for word in [
        "the",
        "",
        "-",
        "1700000000",
        "1700000000-",
        "1700000000-ab1",
        "1700000000-ab12x",
        "2026-12-24",
        "well-known",
    ] {
        assert!(!is_id(word), "{word}");
    }
}

#[test]
fn a_list_of_hundreds_has_every_session_with_a_task_newest_first() {
    let scratch = Scratch::new("hundreds");
    let sessions = scratch.sessions();
    for n in 0..300 {
        saved(&sessions, &format!("{n}-s"), n);
    }
    std::fs::write(scratch.0.join("1-odd.jsonl"), "not json\n").unwrap();
    // One a crash left with no task: nothing to go on with.
    let header = r#"{"type":"session","id":"2-bare","created":5,"workspace":"/repo"}"#;
    std::fs::write(scratch.0.join("2-bare.jsonl"), format!("{header}\n")).unwrap();
    let listed: Vec<u64> = all(&sessions).iter().map(|s| s.updated).collect();
    assert_eq!(listed, (0..300).rev().collect::<Vec<_>>());
    assert_eq!(
        sessions.load("missing").unwrap_err(),
        HistoryError::NotFound("missing".into())
    );
}

#[test]
fn the_newest_wanted_are_found_by_their_first_lines_and_no_older_one_is_opened() {
    let scratch = Scratch::new("newest");
    let sessions = scratch.sessions();
    std::fs::create_dir_all(&scratch.0).unwrap();
    // By its own name, place and time, with a task or only begun.
    let write = |id: &str, workspace: &str, at: u64, tasks: &str| {
        let header =
            format!(r#"{{"type":"session","id":"{id}","created":1,"workspace":"{workspace}"}}"#);
        let path = scratch.0.join(format!("{id}.jsonl"));
        std::fs::write(&path, format!("{header}\n{tasks}")).unwrap();
        let file = File::options().append(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(at))
            .unwrap();
    };
    let task = |at: u64| {
        format!(r#"{{"type":"turn","goal":"g","answer":"a","status":"done","at":{at}}}"#) + "\n"
    };
    for n in 0..200 {
        write(&format!("else-{n}"), "/else", 1_000 + n, &task(1_000 + n));
    }
    write("oldest", "/here", 1, &task(1));
    write("older", "/here", 2, &task(2));
    // Its title was made after the task of the next one ended.
    write("titled", "/here", 5, &task(3));
    write("newest", "/here", 4, &task(4));
    write("bare", "/here", 6, "");
    let asked = std::sync::Mutex::new(vec![]);
    let found = sessions.newest(3, &|begun| {
        assert!(begun.turns.is_empty(), "no task of it was read");
        asked.lock().unwrap().push(begun.id.clone());
        begun.workspace == "/here"
    });
    let ids: Vec<&str> = found.iter().map(|session| session.id.as_str()).collect();
    // One with no task takes no place.
    assert_eq!(ids, ["newest", "titled", "older"]);
    assert!(found.iter().all(|session| session.turns.len() == 1));
    let asked = asked.into_inner().unwrap();
    assert!(
        asked.len() <= 200 + 4,
        "none after the last one found: {}",
        asked.len()
    );
    assert!(!asked.contains(&"oldest".to_string()));
}

#[test]
fn a_file_that_does_not_start_as_a_session_is_called_so_when_loaded() {
    let scratch = Scratch::new("not-a-session");
    let sessions = scratch.sessions();
    std::fs::create_dir_all(&scratch.0).unwrap();
    std::fs::write(scratch.0.join("1-odd.jsonl"), "not json\n").unwrap();
    let error = sessions.load("1-odd").unwrap_err().to_string();
    assert!(
        error.starts_with("session 1-odd is not a session: "),
        "{error}"
    );
}

#[test]
fn what_a_task_spent_is_kept_and_a_step_that_spent_nothing_says_nothing() {
    let scratch = Scratch::new("spent");
    let sessions = scratch.sessions();
    let session = sessions.start();
    let model = Step {
        what: "model".into(),
        spent: Spent {
            input_tokens: 12_000,
            cached_tokens: 9_000,
            output_tokens: 300,
            cost: 0.0125,
            ..Default::default()
        },
        ..Default::default()
    };
    let call = Step {
        what: "bash".into(),
        ..Default::default()
    };
    let record = sessions.hold(&session).unwrap();
    record
        .turn(&Turn {
            steps: vec![model.clone(), call],
            ..turn("fix it", 1)
        })
        .unwrap();
    assert_eq!(scratch.file(&session.id).matches(r#""spent""#).count(), 1);
    let back = sessions.load(&session.id).unwrap();
    assert_eq!(
        back.turns[0].steps,
        [
            model,
            Step {
                what: "bash".into(),
                ..Default::default()
            }
        ]
    );
}

#[test]
fn abrupt_crash_mid_task_recovers_all_steps_spend_and_conversation_with_blobs() {
    use contracts::chat::Message;
    let scratch = Scratch::new("wal-crash");
    let sessions = scratch.sessions();
    let session = sessions.start();
    let record = sessions.hold(&session).unwrap();
    record
        .begin_task(1, "refactor parser", "claude", 100)
        .unwrap();
    record.checkpoint("refactor parser", 0).unwrap();
    let big = "x".repeat(32 * 1024);
    record.message(&Message::System("rules".into())).unwrap();
    record
        .message(&Message::User("refactor parser".into()))
        .unwrap();
    record
        .message(&Message::ToolResult {
            id: "c1".into(),
            content: big.clone(),
            seen: vec![],
            failed: false,
        })
        .unwrap();
    let model_step = Step {
        what: "model".into(),
        detail: "1000 in".into(),
        model: "claude".into(),
        at_ms: 10,
        ms: 500,
        spent: Spent {
            input_tokens: 1000,
            output_tokens: 200,
            cost: 0.02,
            ..Default::default()
        },
        ..Default::default()
    };
    record.step_start(1, "", &model_step).unwrap();
    let done_call = Step {
        what: "bash".into(),
        detail: "cargo test".into(),
        at_ms: 600,
        ..Default::default()
    };
    record.step_start(1, "c1", &done_call).unwrap();
    record.step_end(1, "c1", 320, false).unwrap();
    let inflight = Step {
        what: "bash".into(),
        detail: "cargo build".into(),
        at_ms: 1000,
        ..Default::default()
    };
    record.step_start(1, "c2", &inflight).unwrap();
    // Simulate SIGKILL: drop without end_task and append a torn half-line.
    drop(record);
    let mut raw = std::fs::OpenOptions::new()
        .append(true)
        .open(scratch.0.join(format!("{}.jsonl", session.id)))
        .unwrap();
    std::io::Write::write_all(&mut raw, br#"{"type":"step_end","task_id":1"#).unwrap();
    drop(raw);

    let loaded = sessions.load(&session.id).unwrap();
    assert_eq!(loaded.turns.len(), 1);
    assert_eq!(loaded.turns[0].status, "interrupted");
    assert_eq!(loaded.turns[0].goal, "refactor parser");
    assert_eq!(loaded.turns[0].steps.len(), 3);
    assert_eq!(loaded.turns[0].steps[0].spent.cost, 0.02);
    assert_eq!(loaded.turns[0].steps[1].ms, 320);
    assert!(!loaded.turns[0].steps[1].failed);
    assert!(
        loaded.turns[0].steps[2].failed,
        "in-flight call marked failed on crash"
    );
    assert_eq!(loaded.conversation.len(), 3);
    assert_eq!(
        loaded.conversation[2],
        Message::ToolResult {
            id: "c1".into(),
            content: big,
            seen: vec![],
            failed: false,
        },
        "blob hydrated back identically"
    );
    assert_eq!(loaded.checkpoints.len(), 1);
    assert!(loaded.seq >= 8);
    // Re-holding truncates the torn tail cleanly and continues from the last seq.
    let resumed = sessions.hold(&loaded).unwrap();
    resumed.begin_task(2, "continue", "claude", 200).unwrap();
    resumed.end_task(2, "done", "Finished.", 210).unwrap();
    let again = sessions.load(&session.id).unwrap();
    assert_eq!(again.turns.len(), 2);
    assert_eq!(again.turns[1].answer, "Finished.");
    assert_eq!(all(&sessions).len(), 1, "crashed session is listed");
    // Path traversal ids are rejected.
    assert_eq!(
        sessions.load("../evil").unwrap_err(),
        HistoryError::NotFound("../evil".into())
    );
}

#[test]
fn index_caches_metadata_and_invalidates_on_change_or_delete() {
    let scratch = Scratch::new("index");
    let sessions = scratch.sessions();
    let s1 = saved(&sessions, "10-one", 10);
    let _s2 = saved(&sessions, "20-two", 20);
    assert_eq!(sessions.count(&|_| true), 2);
    assert!(scratch.0.join("index.json").exists(), "index created");
    assert_eq!(sessions.named(&s1.id).unwrap().goal, "a task");
    // Updating the session changes (len, mtime) and refreshes the index automatically.
    let writer = sessions.hold(&s1).unwrap();
    writer.title("Renamed task").unwrap();
    drop(writer);
    assert_eq!(sessions.named(&s1.id).unwrap().title, "Renamed task");
    // Deleting one session prunes it from the index on next count.
    std::fs::remove_file(scratch.0.join("20-two.jsonl")).unwrap();
    assert_eq!(sessions.count(&|_| true), 1);
}

#[test]
fn lock_owner_metadata_and_live_tail_work_while_session_is_held() {
    let scratch = Scratch::new("tail");
    let sessions = scratch.sessions();
    let session = sessions.start();
    let writer = sessions.hold(&session).unwrap();
    writer.begin_task(1, "watch build", "gpt", 100).unwrap();
    assert!(sessions.is_held(&session.id));
    let owner = sessions.held_owner(&session.id).expect("owner metadata");
    assert_eq!(owner.pid, std::process::id());
    let (events, offset) = sessions.tail(&session.id, 0).unwrap();
    assert_eq!(events.len(), 1);
    assert!(matches!(events[0], TailEvent::TaskBegin { task_id: 1, .. }));
    // Append a torn partial line and verify tail leaves the offset before it until completed.
    // On Unix, raw append can happen while the writer holds flock; on Windows the exclusive share
    // mode prevents opening a second write handle simultaneously, so test torn-tail behavior via a
    // separate unheld file copy on Windows (P2-15).
    #[cfg(unix)]
    {
        let path = scratch.0.join(format!("{}.jsonl", session.id));
        let mut raw = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut raw, br#"{"type":"title","title":"par"#).unwrap();
        drop(raw);
        let (none, same) = sessions.tail(&session.id, offset).unwrap();
        assert!(none.is_empty());
        assert_eq!(same, offset);
        let mut raw = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut raw, b"tial\"}\n").unwrap();
        drop(raw);
        writer.end_task(1, "done", "All green.", 110).unwrap();
        let (more, end_offset) = sessions.tail(&session.id, offset).unwrap();
        assert!(end_offset > offset);
        assert_eq!(more.len(), 2);
        assert!(matches!(&more[0], TailEvent::Title(t) if t == "partial"));
        assert!(matches!(&more[1], TailEvent::TaskEnd { answer, .. } if answer == "All green."));
    }
    #[cfg(windows)]
    {
        writer.end_task(1, "done", "All green.", 110).unwrap();
        let (more, end_offset) = sessions.tail(&session.id, offset).unwrap();
        assert!(end_offset > offset);
        assert_eq!(more.len(), 1);
        assert!(matches!(&more[0], TailEvent::TaskEnd { answer, .. } if answer == "All green."));
    }
    drop(writer);
    assert!(!sessions.is_held(&session.id));
    assert!(sessions.held_owner(&session.id).is_none());
}

#[test]
fn fork_copies_full_conversation_while_source_is_held_and_stays_top_level() {
    use contracts::chat::Message;
    let scratch = Scratch::new("fork");
    let sessions = scratch.sessions();
    let mut src = sessions.start();
    src.workspace = "/repo".into();
    let writer = sessions.hold(&src).unwrap();
    writer.begin_task(1, "inspect code", "claude", 100).unwrap();
    writer.checkpoint("inspect code", 0).unwrap();
    writer.message(&Message::System("rules".into())).unwrap();
    writer
        .message(&Message::User("inspect code".into()))
        .unwrap();
    writer.end_task(1, "done", "Found it.", 110).unwrap();
    writer.title("Code inspection").unwrap();
    // Fork while source is still actively held by writer!
    let forked = sessions.fork(&src.id, "").unwrap();
    assert_ne!(forked.id, src.id);
    assert!(
        !forked.is_agent(),
        "user fork must not be hidden as subagent"
    );
    assert_eq!(forked.forked_from.as_deref(), Some(src.id.as_str()));
    assert_eq!(forked.title, "Code inspection (fork)");
    assert_eq!(forked.turns.len(), 1);
    assert_eq!(forked.conversation.len(), 2);
    assert_eq!(forked.checkpoints.len(), 1);
    // Fork can be held and written to independently while original stays held.
    let fork_writer = sessions.hold(&forked).unwrap();
    fork_writer
        .begin_task(2, "try plan B", "claude", 120)
        .unwrap();
    fork_writer.end_task(2, "done", "Plan B ok.", 130).unwrap();
    drop(fork_writer);
    drop(writer);
    assert_eq!(sessions.load(&src.id).unwrap().turns.len(), 1);
    assert_eq!(sessions.load(&forked.id).unwrap().turns.len(), 2);
}

#[test]
fn delta_sync_fast_forwards_with_blobs_and_auto_forks_on_divergence() {
    use contracts::chat::Message;
    let a_dir = Scratch::new("sync-a");
    let b_dir = Scratch::new("sync-b");
    let a = a_dir.sessions();
    let b = b_dir.sessions();
    let mut s = a.start();
    s.workspace = "/repo".into();
    let big = "z".repeat(24 * 1024);
    let w = a.hold(&s).unwrap();
    w.begin_task(1, "step one", "claude", 10).unwrap();
    w.message(&Message::User(big.clone())).unwrap();
    w.end_task(1, "done", "ok1", 20).unwrap();
    drop(w);

    // 1. Initial sync from A -> B (includes externalized blob).
    let d1 = a.export_delta(&s.id, 0).unwrap();
    assert_eq!(d1.blobs.len(), 1, "blob bundled in delta");
    assert_eq!(
        b.apply_delta(&d1).unwrap(),
        SyncOutcome::Appended {
            session_id: s.id.clone(),
            to_seq: d1.to_seq,
        }
    );
    let b_loaded = b.load(&s.id).unwrap();
    assert_eq!(b_loaded.conversation[0], Message::User(big));
    // Re-applying identical delta is idempotent.
    assert_eq!(b.apply_delta(&d1).unwrap(), SyncOutcome::UpToDate);

    // 2. Linear fast-forward: A advances, exports incremental delta, B applies.
    let mid_seq = d1.to_seq;
    let s_a = a.load(&s.id).unwrap();
    let w = a.hold(&s_a).unwrap();
    w.begin_task(2, "step two", "claude", 30).unwrap();
    w.end_task(2, "done", "ok2", 40).unwrap();
    drop(w);
    let d2 = a.export_delta(&s.id, mid_seq).unwrap();
    assert_eq!(
        b.apply_delta(&d2).unwrap(),
        SyncOutcome::Appended {
            session_id: s.id.clone(),
            to_seq: d2.to_seq,
        }
    );
    assert_eq!(b.load(&s.id).unwrap().turns.len(), 2);

    // 3. Divergent conflict: both A and B record different task 3 from the same seq!
    let fork_seq = d2.to_seq;
    let s_a = a.load(&s.id).unwrap();
    let wa = a.hold(&s_a).unwrap();
    wa.begin_task(3, "branch A", "claude", 50).unwrap();
    wa.end_task(3, "done", "from A", 60).unwrap();
    drop(wa);
    let s_b = b.load(&s.id).unwrap();
    let wb = b.hold(&s_b).unwrap();
    wb.begin_task(3, "branch B", "claude", 55).unwrap();
    wb.end_task(3, "done", "from B", 65).unwrap();
    drop(wb);

    let d3_a = a.export_delta(&s.id, fork_seq).unwrap();
    let SyncOutcome::Forked {
        original, forked, ..
    } = b.apply_delta(&d3_a).unwrap()
    else {
        panic!("expected automatic fork on divergent histories");
    };
    assert_eq!(original, s.id);
    assert_ne!(forked, s.id);
    let b_orig = b.load(&s.id).unwrap();
    let b_fork = b.load(&forked).unwrap();
    assert_eq!(b_orig.turns.last().unwrap().answer, "from B");
    assert_eq!(b_fork.turns.last().unwrap().answer, "from A");
    assert_eq!(b_fork.forked_from.as_deref(), Some(s.id.as_str()));
    assert!(!b_fork.is_agent());

    // 4. Tampered blob hash is rejected.
    let mut tampered = d1;
    for value in tampered.blobs.values_mut() {
        *value = "corrupted".into();
    }
    assert!(b.apply_delta(&tampered).is_err());
}

#[test]
fn sync_handles_legacy_reapply_titles_and_base_mismatch() {
    let sa = Scratch::new("sync-edge-a");
    let sb = Scratch::new("sync-edge-b");
    let (a, b) = (sa.sessions(), sb.sessions());

    // 1. Legacy Turn (seq 0) reapplied to B returns UpToDate without duplicating turns.
    let legacy = a.start();
    let wa = a.hold(&legacy).unwrap();
    wa.turn(&turn("old goal", 10)).unwrap();
    drop(wa);
    let d_legacy = a.export_delta(&legacy.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&d_legacy).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    assert_eq!(b.apply_delta(&d_legacy).unwrap(), SyncOutcome::UpToDate);
    assert_eq!(b.load(&legacy.id).unwrap().turns.len(), 1);

    // 2. A title written after a sync does NOT cause a false divergence fork.
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "one", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok1", 20).unwrap();
    drop(wa);
    let d1 = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&d1).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let s_b = b.load(&s.id).unwrap();
    let wb = b.hold(&s_b).unwrap();
    wb.title("Renamed locally").unwrap();
    drop(wb);
    let s_a = a.load(&s.id).unwrap();
    let wa = a.hold(&s_a).unwrap();
    wa.begin_task(2, "two", "claude", 30).unwrap();
    wa.end_task(2, "done", "ok2", 40).unwrap();
    drop(wa);
    let d2 = a.export_delta(&s.id, d1.to_seq).unwrap();
    assert_eq!(
        b.apply_delta(&d2).unwrap(),
        SyncOutcome::Appended {
            session_id: s.id.clone(),
            to_seq: d2.to_seq,
        }
    );

    // 3. Base hash mismatch with from_seq > 0 returns an error instead of splicing wrong prefix.
    let mut bad_base = d2;
    bad_base.base_hash = "0".repeat(64);
    assert!(b.apply_delta(&bad_base).is_err());
}

#[test]
fn blobs_reject_corrupt_reads_and_overwrite_empty_files() {
    use contracts::chat::Message;
    let scratch = Scratch::new("blobs-verify");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let big = "z".repeat(20 * 1024);
    let hash = blobs::sha256_hex(big.as_bytes());
    let blobs_dir = scratch.0.join("blobs");
    std::fs::create_dir_all(&blobs_dir).unwrap();
    let blob_file = blobs_dir.join(&hash);
    // Pre-plant an empty file as left by an abrupt power loss: store() must overwrite it.
    std::fs::write(&blob_file, b"").unwrap();

    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "big", "claude", 10).unwrap();
    w.message(&Message::User(big.clone())).unwrap();
    drop(w);
    assert_eq!(
        sessions.load(&s.id).unwrap().conversation[0],
        Message::User(big)
    );

    // Corrupt the blob on disk: hydration must reject the mismatched payload.
    std::fs::write(&blob_file, b"poisoned").unwrap();
    let loaded = sessions.load(&s.id).unwrap();
    assert!(
        matches!(
            &loaded.conversation[0],
            Message::User(text) if text.contains("missing or corrupt session blob")
        ),
        "{:?}",
        loaded.conversation[0]
    );
}

#[test]
fn interrupted_task_with_no_words_does_not_steal_previous_answer() {
    use contracts::chat::Message;
    let scratch = Scratch::new("no-steal");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "first", "claude", 10).unwrap();
    w.message(&Message::Assistant {
        text: Some("first answer".into()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    w.end_task(1, "done", "first answer", 20).unwrap();
    // Second task crashes before producing any assistant message.
    w.begin_task(2, "second", "claude", 30).unwrap();
    w.message(&Message::User("second".into())).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[1].status, "interrupted");
    assert_eq!(loaded.turns[1].answer, "");
}

#[cfg(unix)]
#[test]
fn opening_an_upgraded_session_tightens_permissions_to_private() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let scratch = Scratch::new("chmod-upgrade");
    // Explicit app-owned directory tightening (`ensure_private_dir`) plus file-level `0600`
    // tightening on `hold()` (P1-09).
    let owned = scratch.0.join(".llx/sessions");
    let sessions = Sessions { dir: owned.clone() };
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.turn(&turn("before", 1)).unwrap();
    drop(w);
    let file = owned.join(format!("{}.jsonl", s.id));
    std::fs::set_permissions(&owned, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

    // `hold()` tightens the session file itself, and never implicitly chmods an existing directory
    // unless the caller explicitly invokes `ensure_private_dir` for the default owned directory.
    let reopened = sessions.load(&s.id).unwrap();
    let w = sessions.hold(&reopened).unwrap();
    w.turn(&turn("after", 2)).unwrap();
    drop(w);
    assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o077, 0);
    assert_eq!(std::fs::metadata(&owned).unwrap().mode() & 0o777, 0o755);

    held::ensure_private_dir(&owned).unwrap();
    assert_eq!(std::fs::metadata(&owned).unwrap().mode() & 0o077, 0);
}

#[test]
fn summaries_count_turns_from_index() {
    let scratch = Scratch::new("summaries");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "one", "claude", 10).unwrap();
    w.end_task(1, "done", "ok1", 20).unwrap();
    w.begin_task(2, "two", "claude", 30).unwrap();
    w.end_task(2, "done", "ok2", 40).unwrap();
    w.title("Two tasks").unwrap();
    drop(w);

    let list = sessions.summaries();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, s.id);
    assert_eq!(list[0].turns, 2);
    assert_eq!(list[0].title, "Two tasks");
    assert_eq!(list[0].first_goal, "one");
}

#[test]
fn compaction_snapshot_remaps_checkpoints_recovers_mid_task_answer_and_keeps_seq_monotonic() {
    use contracts::chat::Message;
    let scratch = Scratch::new("compact-ckpt");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/proj-a".into();
    let w = sessions.hold(&s).unwrap();
    // Task 1: places 0..4.
    w.begin_task(1, "task one", "claude", 10).unwrap();
    w.checkpoint("task one", 0).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("Goal: task one".into())).unwrap();
    w.message(&Message::User("work 1".into())).unwrap();
    w.message(&Message::Assistant {
        text: Some("done 1".into()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    w.end_task(1, "done", "done 1", 20).unwrap();
    // Task 2: starts at place 4, adds 6 messages (places 4..10), compacts mid-task to 4 messages
    // with places [0, 1, 8, 9] and next_place 10, then emits assistant text at place 10 and crashes.
    w.begin_task(2, "task two", "claude", 30).unwrap();
    w.checkpoint("task two", 4).unwrap();
    for i in 0..6 {
        w.message(&Message::User(format!("task2 msg {i}"))).unwrap();
    }
    w.snapshot(
        &[
            Message::System("sys".into()),
            Message::User("Goal: task one".into()),
            Message::User("task2 msg 4".into()),
            Message::User("task2 msg 5".into()),
        ],
        &[0, 1, 8, 9],
        10,
    )
    .unwrap();
    w.message(&Message::Assistant {
        text: Some("partial answer after compact".into()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[1].status, "interrupted");
    assert_eq!(
        loaded.turns[1].answer, "partial answer after compact",
        "interrupted task compacted mid-task still recovers its assistant answer"
    );
    assert_eq!(loaded.checkpoints.len(), 2);
    assert_eq!(loaded.checkpoints[0].at, 0);
    assert_eq!(loaded.checkpoints[1].at, 4);
    assert_eq!(loaded.conversation_places, [0, 1, 8, 9, 10]);
    assert_eq!(loaded.conversation_next_place, 11);
    assert_eq!(
        loaded.conversation_places.partition_point(|&p| p < 4),
        2,
        "checkpoint at running place 4 resolves to exact pre-task-2 index 2 in compacted slice"
    );

    // Holding from a stale Session (seq == 0) must still pick up disk max_seq so seqs never repeat.
    let mut stale = sessions.start();
    stale.id.clone_from(&s.id);
    stale.seq = 0;
    let w2 = sessions.hold(&stale).unwrap();
    w2.begin_task(3, "task three", "claude", 40).unwrap();
    w2.checkpoint("task three", 11).unwrap();
    w2.end_task(3, "done", "done 3", 50).unwrap();
    let new_seq = w2.seq();
    drop(w2);
    assert!(
        new_seq > loaded.seq,
        "seq {new_seq} must exceed {}",
        loaded.seq
    );

    let after_t3 = sessions.load(&s.id).unwrap();
    assert_eq!(after_t3.checkpoints.len(), 3);
    assert_eq!(after_t3.checkpoints[2].at, 11);
    assert_eq!(
        after_t3.conversation_places.partition_point(|&p| p < 11),
        5,
        "post-compaction checkpoint at running place 11 resolves to exact slice index 5"
    );
}

#[test]
fn fork_across_directories_drops_old_workspace_conversation() {
    use contracts::chat::Message;
    let scratch = Scratch::new("fork-dir");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/dir-a".into();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "work in a", "claude", 10).unwrap();
    w.configure("plan", true, "/dir-a").unwrap();
    w.checkpoint("work in a", 0).unwrap();
    w.message(&Message::System("sys for a".into())).unwrap();
    w.message(&Message::User("Goal: work in a".into())).unwrap();
    w.end_task(1, "done", "done in a", 20).unwrap();
    w.title("Work A").unwrap();
    drop(w);

    let cross = sessions.fork(&s.id, "/dir-b").unwrap();
    assert_eq!(cross.workspace, "/dir-b");
    assert_eq!(cross.conversation_place(), "/dir-b");
    assert_eq!(cross.turns.len(), 1);
    assert_eq!(cross.title, "Work A (fork)");
    assert_eq!(cross.mode, "plan");
    assert!(
        cross.conversation.is_empty(),
        "cross-directory fork must not copy /dir-a conversation into /dir-b"
    );
    assert!(cross.checkpoints.is_empty());
    assert!(!cross.lean);

    let same = sessions.fork(&s.id, "/dir-a").unwrap();
    assert_eq!(same.workspace, "/dir-a");
    assert_eq!(same.conversation_place(), "/dir-a");
    assert_eq!(same.conversation.len(), 2);
    assert_eq!(same.checkpoints.len(), 1);
    assert!(same.lean);
}

#[test]
fn every_byte_prefix_truncation_keeps_all_readers_consistent() {
    use contracts::chat::Message;
    let scratch = Scratch::new("byte-trunc");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "café task", "claude", 10).unwrap();
    w.message(&Message::User("hello café 🚀".into())).unwrap();
    w.end_task(1, "done", "ok café", 20).unwrap();
    w.title("Title café").unwrap();
    drop(w);

    let full = std::fs::read(scratch.0.join(format!("{}.jsonl", s.id))).unwrap();
    for cut in 0..=full.len() {
        let sub = Scratch::new("byte-trunc-cut");
        std::fs::create_dir_all(&sub.0).unwrap();
        let path = sub.0.join(format!("{}.jsonl", s.id));
        std::fs::write(&path, &full[..cut]).unwrap();
        let store = sub.sessions();
        let loaded = store.load(&s.id);
        let exported = store.export_delta(&s.id, 0);
        let (tailed, tail_offset) = store.tail(&s.id, 0).unwrap();
        let summaries = store.summaries();
        let expected_complete = held::complete_prefix(&full[..cut]).len() as u64;
        assert_eq!(
            tail_offset, expected_complete,
            "tail offset mismatch at cut={cut}"
        );
        let has_complete_header = full[..cut].contains(&b'\n');
        assert_eq!(loaded.is_ok(), has_complete_header, "cut={cut}");
        assert_eq!(
            summaries.len(),
            usize::from(has_complete_header),
            "index summary count mismatch at cut={cut}"
        );
        assert!(
            exported.is_ok(),
            "export must survive partial UTF-8 at cut={cut}"
        );
        if let Ok(session) = loaded {
            let delta = exported.unwrap();
            assert_eq!(
                session.seq, delta.to_seq,
                "load vs export seq mismatch at cut={cut}"
            );
            // Every non-header line in the exported delta corresponds to one tail event.
            assert_eq!(
                tailed.len(),
                delta.lines.len().saturating_sub(1),
                "tail event count vs export mismatch at cut={cut}"
            );
            assert_eq!(
                summaries[0].turns,
                session.turns.len(),
                "summary turns vs loaded turns mismatch at cut={cut}"
            );
            // Opening a writer truncates torn tail; load after truncate must match load before.
            let (locked, writer) = store.hold_loaded(&s.id).unwrap();
            drop(writer);
            assert_eq!(locked.seq, session.seq, "hold_loaded mismatch at cut={cut}");
            assert_eq!(locked.turns.len(), session.turns.len(), "cut={cut}");
            assert_eq!(
                std::fs::metadata(&path).unwrap().len(),
                expected_complete,
                "truncated length mismatch at cut={cut}"
            );
        }
    }
}

#[test]
fn interrupted_task_before_next_task_recovers_assistant_answer() {
    use contracts::chat::Message;
    let scratch = Scratch::new("interrupted-mid");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "first", "claude", 10).unwrap();
    w.message(&Message::Assistant {
        text: Some("partial answer from task 1".into()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    // Simulate crash (no TaskEnd for task 1) followed by task 2.
    w.begin_task(2, "second", "claude", 20).unwrap();
    w.end_task(2, "done", "done 2", 30).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[0].status, "interrupted");
    assert_eq!(loaded.turns[0].answer, "partial answer from task 1");
    assert_eq!(loaded.turns[1].status, "done");
}

#[test]
fn parallel_tool_results_persisted_out_of_order_replay_in_call_order() {
    use contracts::chat::{Message, ToolCall};
    let scratch = Scratch::new("parallel-order");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "parallel", "claude", 10).unwrap();
    w.message(&Message::Assistant {
        text: None,
        calls: vec![
            ToolCall {
                id: "c1".into(),
                name: "bash".into(),
                arguments: serde_json::json!({}),
            },
            ToolCall {
                id: "c2".into(),
                name: "bash".into(),
                arguments: serde_json::json!({}),
            },
            ToolCall {
                id: "c3".into(),
                name: "bash".into(),
                arguments: serde_json::json!({}),
            },
        ],
        carried: vec![],
    })
    .unwrap();
    // Persist results in reverse completion order (c3, c1, c2).
    for id in ["c3", "c1", "c2"] {
        w.message(&Message::ToolResult {
            id: id.into(),
            content: format!("res-{id}"),
            seen: vec![],
            failed: false,
        })
        .unwrap();
    }
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    let ids: Vec<&str> = loaded.conversation[1..]
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { id, .. } => Some(id.as_str()),
            Message::System(_)
            | Message::User(_)
            | Message::Assistant { .. }
            | Message::Image { .. } => None,
        })
        .collect();
    assert_eq!(ids, ["c1", "c2", "c3"]);
}

#[test]
fn index_tracks_config_workspace_and_cross_dir_fork_keeps_turns_workspace() {
    let scratch = Scratch::new("ws-index");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/dir-a".into();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "one", "claude", 10).unwrap();
    w.configure("default", false, "/dir-b").unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);

    let summaries = sessions.summaries();
    assert_eq!(summaries[0].workspace, "/dir-b");

    let forked = sessions.fork(&s.id, "/dir-c").unwrap();
    assert_eq!(forked.workspace, "/dir-c");
    assert_eq!(forked.turns_place(), "/dir-b");
    let reloaded = sessions.load(&forked.id).unwrap();
    assert_eq!(reloaded.turns_place(), "/dir-b");
}

#[test]
fn literal_blob_prefix_round_trips_and_does_not_leak_unrelated_blobs() {
    use contracts::chat::Message;
    let scratch = Scratch::new("blob-lit");
    let sessions = scratch.sessions();
    let secret_payload = "secret-from-another-session-".repeat(1000);
    let secret_hash = blobs::store(&scratch.0, secret_payload.as_bytes()).unwrap();
    let spoof = format!("\u{0}llx-blob:{secret_hash}");

    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "spoof", "claude", 10).unwrap();
    w.message(&Message::User(spoof.clone())).unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.conversation, [Message::User(spoof)]);
    let delta = sessions.export_delta(&s.id, 0).unwrap();
    assert!(
        delta.blobs.is_empty(),
        "escaped literal text must never pull unrelated blobs into delta: {:?}",
        delta.blobs.keys().collect::<Vec<_>>()
    );
}

#[cfg(unix)]
#[test]
fn private_dir_does_not_chmod_preexisting_external_directory() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!(
        "shared-external-dir-{}-{}",
        std::process::id(),
        serial()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    held::private_dir(&dir).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        mode, 0o755,
        "pre-existing external LLX_SESSIONS dir must keep its permissions"
    );
}

#[test]
fn sequenced_title_propagates_in_incremental_delta_without_forking() {
    let a = Scratch::new("title-a").sessions();
    let b = Scratch::new("title-b").sessions();
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "one", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok1", 20).unwrap();
    drop(wa);
    let d1 = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&d1).unwrap(),
        SyncOutcome::Appended { .. }
    ));

    // Rename on A after first sync: must be exported in incremental delta and applied cleanly on B.
    let (loaded_a, wa2) = a.hold_loaded(&s.id).unwrap();
    wa2.title("Renamed After Sync").unwrap();
    drop(wa2);
    let d_title = a.export_delta(&loaded_a.id, d1.to_seq).unwrap();
    assert_eq!(d_title.lines.len(), 1);
    assert!(matches!(
        b.apply_delta(&d_title).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    assert_eq!(b.load(&s.id).unwrap().title, "Renamed After Sync");
    assert_eq!(b.apply_delta(&d_title).unwrap(), SyncOutcome::UpToDate);
}

#[test]
fn apply_delta_validates_strictly_recovers_partial_delivery_and_forks_idempotently() {
    use contracts::chat::Message;
    let a_scratch = Scratch::new("sync-hard-a");
    let b_scratch = Scratch::new("sync-hard-b");
    let a = a_scratch.sessions();
    let b = b_scratch.sessions();

    // Create a session with a large externalized blob and multiple tasks.
    let s = a.start();
    let w = a.hold(&s).unwrap();
    w.begin_task(1, "t1", "claude", 10).unwrap();
    w.message(&Message::User("x".repeat(20 * 1024))).unwrap();
    w.end_task(1, "done", "ok1", 20).unwrap();
    w.begin_task(2, "t2", "claude", 30).unwrap();
    w.message(&Message::User("second".into())).unwrap();
    w.end_task(2, "done", "ok2", 40).unwrap();
    drop(w);

    let full = a.export_delta(&s.id, 0).unwrap();
    assert_eq!(full.blobs.len(), 1);

    // 1. Missing referenced blob is rejected before creating the session.
    let mut missing_blob = full.clone();
    missing_blob.blobs.clear();
    assert!(b.apply_delta(&missing_blob).is_err());
    assert!(!b_scratch.0.join(format!("{}.jsonl", s.id)).exists());

    // 2. Corrupt/mismatched header session_id or out-of-order seq is rejected.
    let mut wrong_id = full.clone();
    wrong_id.session_id = "other-id".into();
    assert!(b.apply_delta(&wrong_id).is_err());
    let mut bad_to_seq = full.clone();
    bad_to_seq.to_seq += 10;
    assert!(b.apply_delta(&bad_to_seq).is_err());

    // 3. Apply valid delta up to task 1, then simulate partial delivery of task 2 (crashed midway).
    let task1_only = Delta {
        session_id: s.id.clone(),
        from_seq: 0,
        to_seq: 3,
        lines: full.lines[..4].to_vec(),
        blobs: full.blobs.clone(),
        base_hash: String::new(),
    };
    assert!(matches!(
        b.apply_delta(&task1_only).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let d_t2 = a.export_delta(&s.id, 3).unwrap();
    // Empty delta with wrong base_hash on from_seq > 0 MUST fail (never UpToDate).
    let empty_bad_base = Delta {
        session_id: s.id.clone(),
        from_seq: 3,
        to_seq: 3,
        lines: vec![],
        blobs: Default::default(),
        base_hash: "a".repeat(64),
    };
    assert!(b.apply_delta(&empty_bad_base).is_err());
    // Missing base_hash on from_seq > 0 MUST fail.
    let mut no_base = d_t2.clone();
    no_base.base_hash.clear();
    assert!(b.apply_delta(&no_base).is_err());

    // Simulate B having only the first line of d_t2 (seq 4) before a crash, then retrying d_t2.
    let partial_line = format!("{}\n", d_t2.lines[0]);
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .append(true)
        .open(b_scratch.0.join(format!("{}.jsonl", s.id)))
        .unwrap()
        .write_all(partial_line.as_bytes())
        .unwrap();
    assert_eq!(
        b.apply_delta(&d_t2).unwrap(),
        SyncOutcome::Appended {
            session_id: s.id.clone(),
            to_seq: d_t2.to_seq,
        },
        "retrying a partially delivered delta must append only the missing suffix, not fork"
    );
    assert_eq!(b.load(&s.id).unwrap().turns.len(), 2);

    // 4. True divergence creates a deterministic conflict fork; retries are idempotent.
    let (_, wb) = b.hold_loaded(&s.id).unwrap();
    wb.begin_task(3, "b-branch", "claude", 50).unwrap();
    wb.end_task(3, "done", "b-ok", 60).unwrap();
    drop(wb);
    let (_, wa) = a.hold_loaded(&s.id).unwrap();
    wa.begin_task(3, "a-branch", "claude", 51).unwrap();
    wa.end_task(3, "done", "a-ok", 61).unwrap();
    drop(wa);
    let d_conflict = a.export_delta(&s.id, d_t2.to_seq).unwrap();
    let first_fork = b.apply_delta(&d_conflict).unwrap();
    let second_fork = b.apply_delta(&d_conflict).unwrap();
    assert_eq!(first_fork, second_fork, "conflict fork must be idempotent");
    assert!(matches!(first_fork, SyncOutcome::Forked { .. }));

    // 5. Missing blob on disk makes export_delta fail instead of silently dropping it.
    for entry in std::fs::read_dir(a_scratch.0.join("blobs")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    assert!(a.export_delta(&s.id, 0).is_err());
}

#[test]
fn concurrent_apply_delta_and_tail_display_invariants() {
    use contracts::chat::Message;
    let a_scratch = Scratch::new("conc-a");
    let b_scratch = Scratch::new("conc-b");
    let a = a_scratch.sessions();
    let s = a.start();
    let w = a.hold(&s).unwrap();
    w.begin_task(1, "concurrent", "claude", 10).unwrap();
    w.message(&Message::User("y".repeat(20 * 1024))).unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);

    let delta = a.export_delta(&s.id, 0).unwrap();
    let dir = b_scratch.0.clone();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..4 {
            let d = delta.clone();
            let dir = dir.clone();
            handles.push(
                std::thread::Builder::new()
                    .name("llx-sync-test".into())
                    .spawn_scoped(scope, move || {
                        let store = Sessions { dir };
                        store.apply_delta(&d)
                    })
                    .unwrap(),
            );
        }
        let mut ok_count = 0;
        for handle in handles {
            match handle.join().unwrap() {
                Ok(SyncOutcome::Appended { .. } | SyncOutcome::UpToDate) => ok_count += 1,
                Err(HistoryError::Held(_)) => {}
                other => panic!("unexpected concurrent apply_delta outcome: {other:?}"),
            }
        }
        assert!(ok_count >= 1);
    });
    let b = b_scratch.sessions();
    let loaded = b.load(&s.id).unwrap();
    assert_eq!(
        loaded.turns.len(),
        1,
        "no duplicate turns after concurrent apply"
    );

    // Display-only tail must skip `Line::Msg` and never hydrate missing blobs.
    for entry in std::fs::read_dir(b_scratch.0.join("blobs")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let (events, _) = b.tail_display(&s.id, 0).unwrap();
    assert!(
        events.iter().all(|e| !matches!(e, TailEvent::Message(_))),
        "tail_display must omit message payloads"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TailEvent::TaskEnd { .. }))
    );
}

#[test]
fn linear_sync_with_title_and_next_task_never_creates_false_fork() {
    // Astra P1-02: task -> sync -> title -> sync -> task -> sync -> retry must stay one linear ID.
    let a_scratch = Scratch::new("p1-02-a");
    let b_scratch = Scratch::new("p1-02-b");
    let (a, b) = (a_scratch.sessions(), b_scratch.sessions());
    let s = a.start();

    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "task one", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok1", 20).unwrap();
    drop(wa);
    let d1 = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&d1).unwrap(),
        SyncOutcome::Appended { .. }
    ));

    let (_, wa) = a.hold_loaded(&s.id).unwrap();
    wa.title("Session title").unwrap();
    drop(wa);
    let d2 = a.export_delta(&s.id, d1.to_seq).unwrap();
    assert!(matches!(
        b.apply_delta(&d2).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    assert_eq!(b.apply_delta(&d2).unwrap(), SyncOutcome::UpToDate);

    let (_, wa) = a.hold_loaded(&s.id).unwrap();
    wa.begin_task(2, "task two", "claude", 30).unwrap();
    wa.end_task(2, "done", "ok2", 40).unwrap();
    drop(wa);
    let d3 = a.export_delta(&s.id, d2.to_seq).unwrap();
    assert!(
        matches!(b.apply_delta(&d3).unwrap(), SyncOutcome::Appended { .. }),
        "task after synced title must fast-forward, never create a conflict fork"
    );
    assert_eq!(b.apply_delta(&d3).unwrap(), SyncOutcome::UpToDate);

    let loaded_b = b.load(&s.id).unwrap();
    assert_eq!(loaded_b.turns.len(), 2);
    assert_eq!(loaded_b.title, "Session title");
    assert_eq!(b.summaries().len(), 1, "no conflict fork created");
}

#[test]
fn redelivering_delta_with_multiple_titles_is_idempotent() {
    let a_scratch = Scratch::new("p1-02-titles-a");
    let b_scratch = Scratch::new("p1-02-titles-b");
    let (a, b) = (a_scratch.sessions(), b_scratch.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "one", "claude", 10).unwrap();
    wa.title("First title").unwrap();
    wa.end_task(1, "done", "ok", 20).unwrap();
    wa.title("Second title").unwrap();
    drop(wa);

    let full = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&full).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let before_bytes = std::fs::read(b_scratch.0.join(format!("{}.jsonl", s.id))).unwrap();
    let before_seq = b.load(&s.id).unwrap().seq;

    assert_eq!(b.apply_delta(&full).unwrap(), SyncOutcome::UpToDate);
    let after_bytes = std::fs::read(b_scratch.0.join(format!("{}.jsonl", s.id))).unwrap();
    let after = b.load(&s.id).unwrap();
    assert_eq!(before_bytes, after_bytes, "WAL bytes must be unchanged");
    assert_eq!(after.title, "Second title");
    assert_eq!(after.seq, before_seq);
}

#[test]
fn delta_validation_rejects_bad_empty_zero_seq_after_tip_and_leaves_no_orphan_blobs() {
    use std::collections::BTreeMap;
    let a_scratch = Scratch::new("p1-03-a");
    let b_scratch = Scratch::new("p1-03-b");
    let (a, b) = (a_scratch.sessions(), b_scratch.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "init", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok", 20).unwrap();
    drop(wa);
    let base = a.export_delta(&s.id, 0).unwrap();
    b.apply_delta(&base).unwrap();

    // 1. Empty delta with to_seq > from_seq must be rejected.
    let bad_empty = Delta {
        session_id: s.id.clone(),
        from_seq: base.to_seq,
        to_seq: base.to_seq + 5,
        lines: vec![],
        blobs: BTreeMap::new(),
        base_hash: "0".repeat(64),
    };
    assert!(b.apply_delta(&bad_empty).is_err());

    // 2. Full delta containing a modern event with seq == 0 must be rejected.
    let bad_zero_seq = Delta {
        session_id: s.id.clone(),
        from_seq: 0,
        to_seq: 0,
        lines: vec![
            base.lines[0].clone(),
            r#"{"type":"task_begin","seq":0,"task_id":1,"goal":"g","at":1}"#.into(),
        ],
        blobs: BTreeMap::new(),
        base_hash: String::new(),
    };
    assert!(b.apply_delta(&bad_zero_seq).is_err());

    // 3. export_delta with after_seq > tip must fail.
    assert!(a.export_delta(&s.id, base.to_seq + 1).is_err());

    // 4. Rejected delta (wrong base_hash) must not leave orphan blobs on disk.
    let payload = "orphan-blob-".repeat(2_000);
    let hash = blobs::sha256_hex(payload.as_bytes());
    let mut bad_blobs = BTreeMap::new();
    bad_blobs.insert(hash.clone(), payload);
    let bad_base = Delta {
        session_id: s.id.clone(),
        from_seq: base.to_seq,
        to_seq: base.to_seq + 1,
        lines: vec![format!(
            r#"{{"type":"task_begin","seq":{},"task_id":2,"goal":"next","at":30}}"#,
            base.to_seq + 1
        )],
        blobs: bad_blobs,
        base_hash: "f".repeat(64),
    };
    assert!(b.apply_delta(&bad_base).is_err());
    assert!(
        blobs::read_blob(&b_scratch.0, &hash).is_none(),
        "rejected delta must write zero blobs"
    );
}

#[test]
fn full_delta_over_empty_existing_file_writes_header_cleanly() {
    let a_scratch = Scratch::new("p1-03-empty-a");
    let b_scratch = Scratch::new("p1-03-empty-b");
    let (a, b) = (a_scratch.sessions(), b_scratch.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "hello", "claude", 10).unwrap();
    wa.end_task(1, "done", "world", 20).unwrap();
    drop(wa);

    std::fs::create_dir_all(&b_scratch.0).unwrap();
    std::fs::write(b_scratch.0.join(format!("{}.jsonl", s.id)), b"").unwrap();
    let full = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&full).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let loaded = b.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 1);
    assert_eq!(loaded.turns[0].answer, "world");
}

#[test]
fn mid_file_corrupt_json_line_fails_with_corrupt_error() {
    let scratch = Scratch::new("p2-03-corrupt");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "ok", "claude", 10).unwrap();
    w.end_task(1, "done", "good", 20).unwrap();
    drop(w);
    let path = scratch.0.join(format!("{}.jsonl", s.id));
    let mut raw = std::fs::read(&path).unwrap();
    raw.extend_from_slice(b"{not valid json}\n");
    std::fs::write(&path, &raw).unwrap();

    assert!(matches!(
        sessions.load(&s.id),
        Err(HistoryError::Corrupt { .. })
    ));
    assert!(matches!(
        sessions.export_delta(&s.id, 0),
        Err(HistoryError::Corrupt { .. })
    ));
}

#[test]
fn lazy_hold_concurrent_with_apply_delta_is_refused() {
    let a_scratch = Scratch::new("p1-04a-a");
    let b_scratch = Scratch::new("p1-04a-b");
    let (a, b) = (a_scratch.sessions(), b_scratch.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "remote", "claude", 10).unwrap();
    wa.end_task(1, "done", "r", 20).unwrap();
    drop(wa);
    let delta = a.export_delta(&s.id, 0).unwrap();

    // Local process lazily reserves the same session id before any task is written.
    let mut local_s = b.start();
    local_s.id.clone_from(&s.id);
    let lazy_writer = b.hold(&local_s).unwrap();
    assert!(
        matches!(b.apply_delta(&delta), Err(HistoryError::Held(_))),
        "apply_delta must respect lazy in-process reservation"
    );
    lazy_writer.begin_task(1, "local", "claude", 30).unwrap();
    lazy_writer.end_task(1, "done", "l", 40).unwrap();
    drop(lazy_writer);
    let loaded = b.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 1);
    assert_eq!(loaded.turns[0].goal, "local");
}

#[test]
fn write_fork_onto_existing_id_refuses_without_overwriting() {
    let scratch = Scratch::new("p1-04b-fork-exists");
    let sessions = scratch.sessions();
    let orig = sessions.start();
    let w = sessions.hold(&orig).unwrap();
    w.begin_task(1, "original", "claude", 10).unwrap();
    w.end_task(1, "done", "keep me", 20).unwrap();

    let mut collider = sessions.start();
    collider.id.clone_from(&orig.id);
    collider.turns.push(turn("evil overwrite", 99));
    assert!(matches!(
        sessions.write_fork(collider),
        Err(HistoryError::Held(_))
    ));
    w.begin_task(2, "still writing", "claude", 30).unwrap();
    w.end_task(2, "done", "intact", 40).unwrap();
    drop(w);

    let loaded = sessions.load(&orig.id).unwrap();
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[0].answer, "keep me");
    assert_eq!(loaded.turns[1].answer, "intact");
}

#[test]
fn partial_rewind_then_cross_workspace_fork_excludes_rewound_turn() {
    use contracts::chat::Message;
    let scratch = Scratch::new("p1-05a-rewind-fork");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/ws/a".into();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "keep task", "claude", 10).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("keep task".into())).unwrap();
    w.end_task(1, "done", "kept", 20).unwrap();
    w.begin_task(2, "rewind me", "claude", 30).unwrap();
    w.message(&Message::User("rewind me".into())).unwrap();
    w.end_task(2, "done", "undone", 40).unwrap();
    w.rewound(2).unwrap();
    drop(w);

    let forked = sessions.fork(&s.id, "/ws/b").unwrap();
    let loaded = sessions.load(&forked.id).unwrap();
    let active: Vec<&str> = loaded
        .active_turn_list()
        .iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active,
        ["keep task"],
        "rewound turn must stay excluded after cross-workspace fork and reload"
    );
}

#[test]
fn crash_then_rewind_never_resurrects_interrupted_task() {
    use contracts::chat::Message;
    let scratch = Scratch::new("p1-05b-crash-rewind");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "good", "claude", 10).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("good".into())).unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    // Task 2 starts at place 2 and crashes (no TaskEnd), then user rewinds back to place 2.
    w.begin_task(2, "crashed then rewound", "claude", 30)
        .unwrap();
    w.message(&Message::User("crashed then rewound".into()))
        .unwrap();
    w.rewound(2).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    // P3 #7: keep the interrupted turn in `turns` for spend accounting while `active_turn_list`
    // excludes it so it is never resurrected into resumed conversation context (P1-05).
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[1].status, "interrupted");
    assert_eq!(loaded.active_turn_list().len(), 1);
    assert_eq!(loaded.active_turn_list()[0].goal, "good");
}

#[test]
fn two_compactions_new_tasks_fork_and_rewind_preserve_exact_upto_and_note_index() {
    use contracts::chat::Message;
    use contracts::history::SnapshotKind;
    let scratch = Scratch::new("p1-06-two-compactions");
    let sessions = scratch.sessions();
    let m0 = Message::System("sys".into());
    let m1 = Message::User("u1".into());
    let m2 = Message::User("u2".into());
    let m3 = Message::User("u3".into());
    let s2 = sessions.start();
    let w = sessions.hold(&s2).unwrap();
    w.begin_task(1, "t1", "claude", 10).unwrap();
    w.message(&m0).unwrap(); // place 0
    w.message(&m1).unwrap(); // place 1
    w.message(&m2).unwrap(); // place 2
    w.message(&m3).unwrap(); // place 3 (next_place = 4)
    let sum1 = Message::User("<summary>after-1</summary>".into());
    w.snapshot_with(
        &[m0.clone(), sum1, m3],
        &[0, 2, 3],
        4,
        SnapshotKind::Compaction,
        Some(3),
        Some(1),
    )
    .unwrap();
    let m4 = Message::User("u4".into()); // place 4
    let m5 = Message::User("u5".into()); // place 5
    w.message(&m4).unwrap();
    w.message(&m5).unwrap();
    let sum2 = Message::User("<summary>after-2</summary>".into());
    w.snapshot_with(
        &[m0.clone(), sum2, m5],
        &[0, 4, 5],
        6,
        SnapshotKind::Compaction,
        Some(5),
        Some(1),
    )
    .unwrap();
    // New task after compaction 2 (breaks suffix matching if a heuristic were used!).
    w.message(&Message::User("u6-new-task".into())).unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);

    let forked = sessions.fork(&s2.id, "").unwrap();
    let loaded = sessions.load(&forked.id).unwrap();
    assert_eq!(loaded.conversation_note, Some(1));
    assert_eq!(loaded.conversation_prior.len(), 2);
    assert_eq!(loaded.conversation_prior[0].upto, 3);
    assert_eq!(loaded.conversation_prior[0].note_index, None);
    assert_eq!(loaded.conversation_prior[1].upto, 5);
    assert_eq!(loaded.conversation_prior[1].note_index, Some(1));

    // Rewinding the fork back past compaction 2 (to place 4) restores prior[1] with note_index=1,
    // and rewinding past compaction 1 (to place 2) restores prior[0] with note_index=None!
    let (_, wf) = sessions.hold_loaded(&forked.id).unwrap();
    wf.rewound(4).unwrap();
    drop(wf);
    let after_r1 = sessions.load(&forked.id).unwrap();
    assert_eq!(after_r1.conversation_note, Some(1));
    assert_eq!(after_r1.conversation_prior.len(), 1);
    assert_eq!(after_r1.conversation_prior[0].upto, 3);

    let (_, wf) = sessions.hold_loaded(&forked.id).unwrap();
    wf.rewound(2).unwrap();
    drop(wf);
    let after_r2 = sessions.load(&forked.id).unwrap();
    assert_eq!(after_r2.conversation_note, None);
    assert!(after_r2.conversation_prior.is_empty());
    assert_eq!(after_r2.conversation, vec![m0, m1]);
}

#[cfg(unix)]
#[test]
fn external_sessions_dir_with_llx_component_keeps_permissions_and_refuses_symlinks() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let scratch = Scratch::new("p1-09-ext");
    let external = scratch.0.join("srv/llx/team");
    std::fs::create_dir_all(&external).unwrap();
    std::fs::set_permissions(&external, std::fs::Permissions::from_mode(0o755)).unwrap();
    let sessions = Sessions {
        dir: external.clone(),
    };
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.turn(&turn("ext", 1)).unwrap();
    drop(w);
    assert_eq!(
        std::fs::metadata(&external).unwrap().mode() & 0o777,
        0o755,
        "external LLX_SESSIONS dir containing /llx/ must keep its configured permissions"
    );

    // Symlink at `<id>.jsonl` must be refused by `hold()` and `exists()`.
    let decoy = scratch.0.join("decoy.txt");
    std::fs::write(&decoy, "do not touch").unwrap();
    let sym = external.join("1700000000-dead.jsonl");
    symlink(&decoy, &sym).unwrap();
    assert!(sessions.exists("1700000000-dead").is_err());
    let mut bad = sessions.start();
    bad.id = "1700000000-dead".into();
    assert!(sessions.hold(&bad).is_err());
    assert_eq!(std::fs::read_to_string(&decoy).unwrap(), "do not touch");
}

#[test]
fn interrupted_assistant_with_escaped_blob_prefix_stays_literal() {
    use contracts::chat::Message;
    let scratch = Scratch::new("p2-02-no-double-hydrate");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    let secret_payload = "secret-blob-contents-".repeat(1_000);
    let hash = blobs::store(&scratch.0, secret_payload.as_bytes()).unwrap();
    let literal = format!("\0llx-blob:{hash}");
    w.begin_task(1, "literal test", "claude", 10).unwrap();
    w.message(&Message::Assistant {
        text: Some(literal.clone()),
        calls: vec![],
        carried: vec![],
    })
    .unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 1);
    assert_eq!(loaded.turns[0].status, "interrupted");
    assert_eq!(
        loaded.turns[0].answer, literal,
        "escaped blob marker in interrupted assistant message must never double-hydrate"
    );
}

#[test]
fn cold_begun_and_newest_match_refreshed_summaries_after_workspace_change() {
    let scratch = Scratch::new("p2-06-cold-index");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/ws/old".into();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "moved", "claude", 10).unwrap();
    w.configure("code", false, "/ws/new").unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);
    // Ensure index.json is absent (cold path).
    let _ = std::fs::remove_file(scratch.0.join("index.json"));

    let cold_newest = sessions.newest(1, &|sess| sess.workspace == "/ws/new");
    let summaries = sessions.summaries();
    assert_eq!(cold_newest.len(), 1);
    assert_eq!(cold_newest[0].id, s.id);
    assert_eq!(summaries[0].id, s.id);
    assert_eq!(summaries[0].workspace, "/ws/new");
}

#[test]
fn legacy_0_18_0_file_with_newline_after_truncated_line_loads_and_upgrades_cleanly() {
    let scratch = Scratch::new("p2-b-legacy-0-18-0");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let sessions = scratch.sessions();
    let id = "1700000000-0180";
    let path = scratch.0.join(format!("{id}.jsonl"));
    // 0.18.0 appended `\n` after a truncated line on reopen and kept writing legacy `turn` lines.
    let legacy = concat!(
        r#"{"type":"session","id":"1700000000-0180","created":10,"workspace":"/ws/old"}"#,
        "\n",
        r#"{"type":"turn","goal":"first","answer":"a1","status":"done","at":11}"#,
        "\n",
        r#"{"type":"turn","goal":"trunca"#,
        "\n",
        r#"{"type":"turn","goal":"second","answer":"a2","status":"done","at":12}"#,
        "\n",
    );
    std::fs::write(&path, legacy).unwrap();

    let loaded = sessions.load(id).unwrap();
    assert_eq!(loaded.turns.len(), 2);
    assert_eq!(loaded.turns[0].goal, "first");
    assert_eq!(loaded.turns[1].goal, "second");
    let delta = sessions.export_delta(id, 0).unwrap();
    assert_eq!(delta.lines.len(), 3);

    // Resuming the legacy file on modern WAL (`seq > 0`) still loads cleanly, while corruption
    // AFTER a sequenced event must still fail with `HistoryError::Corrupt`.
    let (_, w) = sessions.hold_loaded(id).unwrap();
    w.begin_task(3, "third", "claude", 20).unwrap();
    w.end_task(3, "done", "a3", 30).unwrap();
    drop(w);
    assert_eq!(sessions.load(id).unwrap().turns.len(), 3);

    let mut raw = std::fs::read(&path).unwrap();
    raw.extend_from_slice(b"{corrupt modern wal}\n");
    std::fs::write(&path, raw).unwrap();
    assert!(matches!(
        sessions.load(id),
        Err(HistoryError::Corrupt { .. })
    ));
    assert!(matches!(
        sessions.export_delta(id, 0),
        Err(HistoryError::Corrupt { .. })
    ));
}

#[test]
fn sync_handles_concurrent_title_reexport_and_continued_conflict_fork() {
    let sa = Scratch::new("p2-e-a");
    let sb = Scratch::new("p2-e-b");
    let sc = Scratch::new("p2-e-c");
    let (a, b, c) = (sa.sessions(), sb.sessions(), sc.sessions());

    // Shared base: Task 1 (seq 1..2).
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "base", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok", 20).unwrap();
    drop(wa);
    let d0 = a.export_delta(&s.id, 0).unwrap();
    assert!(matches!(
        b.apply_delta(&d0).unwrap(),
        SyncOutcome::Appended { .. }
    ));

    // E-1: B renames (Title seq 3), while A runs Task 2 (seq 3..4).
    let (_, wb) = b.hold_loaded(&s.id).unwrap();
    wb.title("Renamed on B").unwrap();
    drop(wb);
    let title_delta = b.export_delta(&s.id, 2).unwrap();

    let (_, wa2) = a.hold_loaded(&s.id).unwrap();
    wa2.begin_task(2, "task two on A", "claude", 30).unwrap();
    wa2.end_task(2, "done", "ok2", 40).unwrap();
    drop(wa2);

    assert!(matches!(
        a.apply_delta(&title_delta).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    assert_eq!(a.apply_delta(&title_delta).unwrap(), SyncOutcome::UpToDate);
    let full_from_a = a.export_delta(&s.id, 0).unwrap();
    assert!(
        matches!(
            c.apply_delta(&full_from_a).unwrap(),
            SyncOutcome::Appended { .. }
        ),
        "full export after merging lower-seq remote Title must validate cleanly"
    );
    let loaded_c = c.load(&s.id).unwrap();
    assert_eq!(loaded_c.title, "Renamed on B");
    assert_eq!(loaded_c.turns.len(), 2);

    // E-3: Diverging delta creates conflict fork -> user continues fork locally -> redelivery is
    // still idempotent `SyncOutcome::Forked`, NOT `HistoryError::Held`.
    let (_, wb2) = b.hold_loaded(&s.id).unwrap();
    wb2.begin_task(2, "diverged B", "claude", 50).unwrap();
    wb2.end_task(2, "done", "b2", 60).unwrap();
    drop(wb2);
    let diverging = b.export_delta(&s.id, 0).unwrap();
    let SyncOutcome::Forked { forked, .. } = a.apply_delta(&diverging).unwrap() else {
        panic!("expected divergence fork");
    };
    let (_, wf) = a.hold_loaded(&forked).unwrap();
    wf.begin_task(3, "continued fork", "claude", 70).unwrap();
    wf.end_task(3, "done", "f3", 80).unwrap();
    drop(wf);
    assert_eq!(
        a.apply_delta(&diverging).unwrap(),
        SyncOutcome::Forked {
            original: s.id.clone(),
            forked: forked.clone(),
            to_seq: diverging.to_seq,
        },
        "redelivering diverging delta after continuing conflict fork must stay idempotent"
    );
}

#[test]
fn sync_fast_forward_after_lost_title_ack_does_not_duplicate_title() {
    let sd = Scratch::new("p2-e-d");
    let se = Scratch::new("p2-e-e");
    let (d, e) = (sd.sessions(), se.sessions());
    let s2 = d.start();
    let wd = d.hold(&s2).unwrap();
    wd.begin_task(1, "base", "claude", 10).unwrap();
    wd.end_task(1, "done", "ok", 20).unwrap();
    drop(wd);
    e.apply_delta(&d.export_delta(&s2.id, 0).unwrap()).unwrap();
    let (_, wd2) = d.hold_loaded(&s2.id).unwrap();
    wd2.title("Once Only").unwrap();
    drop(wd2);
    // Peer E receives Title(3), but ACK is lost so D re-exports from seq 2 after Task 2.
    e.apply_delta(&d.export_delta(&s2.id, 2).unwrap()).unwrap();
    let (_, wd3) = d.hold_loaded(&s2.id).unwrap();
    wd3.begin_task(2, "next", "claude", 30).unwrap();
    wd3.end_task(2, "done", "ok2", 40).unwrap();
    drop(wd3);
    let resent = d.export_delta(&s2.id, 2).unwrap();
    assert!(matches!(
        e.apply_delta(&resent).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let raw_e = std::fs::read_to_string(se.0.join(format!("{}.jsonl", s2.id))).unwrap();
    let title_lines = raw_e
        .lines()
        .filter(|line| line.contains(r#""type":"title""#))
        .count();
    assert_eq!(
        title_lines, 1,
        "fast-forward after lost Title ACK must not duplicate Title line: {raw_e}"
    );
}

#[test]
fn rewinding_past_interrupted_task_preserves_spend_while_excluding_from_active_turns() {
    use contracts::chat::Message;
    use contracts::history::{Spent, Step};

    let scratch = Scratch::new("p3-7-interrupted-spend");
    let sessions = scratch.sessions();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "task one", "claude", 10).unwrap();
    w.message(&Message::System("sys".into())).unwrap();
    w.message(&Message::User("task one".into())).unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    // Task 2 starts at place 2, spends tokens, crashes before TaskEnd, then user rewinds to 2.
    w.begin_task(2, "interrupted pricey", "claude", 30).unwrap();
    w.step_start(
        2,
        "",
        &Step {
            what: "model".into(),
            at_ms: 5,
            spent: Spent {
                input_tokens: 500,
                output_tokens: 200,
                cost: 0.05,
                ..Spent::default()
            },
            ..Step::default()
        },
    )
    .unwrap();
    w.rewound(2).unwrap();
    drop(w);

    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 2, "interrupted turn stays for spend");
    assert_eq!(loaded.turns[1].status, "interrupted");
    assert_eq!(loaded.turns[1].steps[0].spent.input_tokens, 500);
    assert_eq!(
        loaded
            .active_turn_list()
            .into_iter()
            .map(|t| t.goal.as_str())
            .collect::<Vec<_>>(),
        ["task one"],
        "rewound interrupted turn must stay excluded from active_turns"
    );
}

#[test]
fn workspace_of_reads_single_session_without_refreshing_directory_index() {
    let scratch = Scratch::new("p3-8-workspace-of");
    let sessions = scratch.sessions();
    let mut s = sessions.start();
    s.workspace = "/ws/first".into();
    let w = sessions.hold(&s).unwrap();
    w.begin_task(1, "hi", "claude", 10).unwrap();
    w.configure("code", false, "/ws/latest").unwrap();
    w.end_task(1, "done", "ok", 20).unwrap();
    drop(w);
    let _ = std::fs::remove_file(scratch.0.join("index.json"));

    assert_eq!(sessions.workspace_of(&s.id).unwrap(), "/ws/latest");
    assert!(
        !scratch.0.join("index.json").exists(),
        "single-id workspace lookup must not trigger full directory index rebuild"
    );
}

#[test]
fn sync_title_merge_prevents_false_fork_rollback_and_converges_concurrent_renames() {
    let (sa, sb) = (Scratch::new("p2-2-a"), Scratch::new("p2-2-b"));
    let (a, b) = (sa.sessions(), sb.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "base", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok", 20).unwrap();
    drop(wa);
    b.apply_delta(&a.export_delta(&s.id, 0).unwrap()).unwrap();

    // B renames (Title seq 3) while A runs Task 2 (seq 3..4).
    let (_, wb) = b.hold_loaded(&s.id).unwrap();
    wb.title("Renamed on B").unwrap();
    drop(wb);
    let (_, wa2) = a.hold_loaded(&s.id).unwrap();
    wa2.begin_task(2, "task two", "claude", 30).unwrap();
    wa2.end_task(2, "done", "ok2", 40).unwrap();
    drop(wa2);

    // 1. A pulls B's Title(3): returned cursor MUST stay <= B's tip (3), not A's local seq (5).
    let b_title = b.export_delta(&s.id, 2).unwrap();
    let SyncOutcome::Appended { to_seq, .. } = a.apply_delta(&b_title).unwrap() else {
        panic!("expected Appended");
    };
    assert_eq!(to_seq, b_title.to_seq, "cursor must not exceed sender tip");
    assert!(b.export_delta(&s.id, to_seq).is_ok());

    // 2. B pulls A's delta (Task 2 + re-sequenced Title(5)), then A runs Task 3 -> NO false fork!
    let a_delta1 = a.export_delta(&s.id, 2).unwrap();
    assert!(matches!(
        b.apply_delta(&a_delta1).unwrap(),
        SyncOutcome::Appended { .. }
    ));
    let (_, wa3) = a.hold_loaded(&s.id).unwrap();
    wa3.begin_task(3, "task three", "claude", 50).unwrap();
    wa3.end_task(3, "done", "ok3", 60).unwrap();
    drop(wa3);
    let a_delta2 = a.export_delta(&s.id, a_delta1.to_seq).unwrap();
    assert!(
        matches!(
            b.apply_delta(&a_delta2).unwrap(),
            SyncOutcome::Appended { .. }
        ),
        "subsequent task after skipped re-sequenced Title must fast-forward without false fork"
    );
    assert_eq!(b.load(&s.id).unwrap().turns.len(), 3);

    // 3. B renames to a newer title; redelivering A's older re-sequenced Title must NOT roll back.
    let (_, wb2) = b.hold_loaded(&s.id).unwrap();
    wb2.title("Newer Name").unwrap();
    drop(wb2);
    assert_eq!(b.apply_delta(&a_delta1).unwrap(), SyncOutcome::UpToDate);
    assert_eq!(b.load(&s.id).unwrap().title, "Newer Name");
}

#[test]
fn sync_concurrent_renames_converge_to_up_to_date_without_ping_pong() {
    let (sa, sb) = (Scratch::new("p2-2-conv-a"), Scratch::new("p2-2-conv-b"));
    let (a, b) = (sa.sessions(), sb.sessions());
    let s = a.start();
    let wa = a.hold(&s).unwrap();
    wa.begin_task(1, "base", "claude", 10).unwrap();
    wa.end_task(1, "done", "ok", 20).unwrap();
    drop(wa);
    b.apply_delta(&a.export_delta(&s.id, 0).unwrap()).unwrap();

    let (_, wa2) = a.hold_loaded(&s.id).unwrap();
    wa2.title("Alpha").unwrap();
    drop(wa2);
    let (_, wb2) = b.hold_loaded(&s.id).unwrap();
    wb2.title("Beta").unwrap();
    drop(wb2);

    // Exchange twice in both directions: must converge to the same title and hit UpToDate.
    let _ = a.apply_delta(&b.export_delta(&s.id, 2).unwrap()).unwrap();
    let _ = b.apply_delta(&a.export_delta(&s.id, 2).unwrap()).unwrap();
    assert_eq!(
        a.apply_delta(&b.export_delta(&s.id, 0).unwrap()).unwrap(),
        SyncOutcome::UpToDate
    );
    assert_eq!(
        b.apply_delta(&a.export_delta(&s.id, 0).unwrap()).unwrap(),
        SyncOutcome::UpToDate
    );
    assert_eq!(a.load(&s.id).unwrap().title, b.load(&s.id).unwrap().title);
}

#[cfg(unix)]
#[test]
fn failed_initial_creation_does_not_poison_journal_with_held() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("p3-1-create-retry");
    let sessions = scratch.sessions();
    std::fs::create_dir_all(&scratch.0).unwrap();
    let s = sessions.start();
    let w = sessions.hold(&s).unwrap();

    // Temporarily make sessions dir read-only so initial materialization fails cleanly.
    std::fs::set_permissions(&scratch.0, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert!(w.begin_task(1, "fail once", "claude", 10).is_err());
    std::fs::set_permissions(&scratch.0, std::fs::Permissions::from_mode(0o700)).unwrap();

    // Next write on the SAME held writer must succeed (not fail with `HistoryError::Held`).
    w.begin_task(1, "succeed now", "claude", 20).unwrap();
    w.end_task(1, "done", "ok", 30).unwrap();
    drop(w);
    let loaded = sessions.load(&s.id).unwrap();
    assert_eq!(loaded.turns.len(), 1);
    assert_eq!(loaded.turns[0].goal, "succeed now");
}
