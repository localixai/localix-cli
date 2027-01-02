//! `sessions` and `resume`: what was saved is listed, and a resumed task is told what the session
//! asked before and is recorded into it.

use crate::common::home::{Home, output, text};
use crate::common::model::{Model, said};

#[test]
fn sessions_and_resume_with_none_saved() {
    let home = Home::new();
    let list = home.run(&["sessions"]);
    assert_eq!(list.status.code(), Some(0));
    assert_eq!(text(&list.stdout), "No saved sessions.\n");
    let resume = home.run_with_key(&["resume", "--last"]);
    assert_eq!(resume.status.code(), Some(3));
    assert!(text(&resume.stderr).contains("llx sessions"));
}

#[test]
fn a_saved_session_is_listed_and_resumed() {
    let home = Home::new();
    home.save_session("1700000000-ab12", "", 1700000000);
    let list = home.run(&["sessions"]);
    assert_eq!(list.status.code(), Some(0));
    let rows = text(&list.stdout);
    assert!(rows.starts_with("1700000000-ab12  "), "{rows}");
    assert!(rows.contains("fix the parser"), "{rows}");
    let model = Model::start(vec![]);
    // The prompt's words need no quotes, as with `exec`.
    let args = ["exec", "resume", "1700000000-ab12", "go", "on", "now"];
    let resume = output(&mut home.with_model(&model, &args));
    assert_eq!(resume.status.code(), Some(0), "{}", text(&resume.stderr));
    let asked = said(&model, 0);
    assert!(
        asked.contains("fix the parser") && asked.contains("go on now"),
        "{asked}"
    );
    let turns = home.session("1700000000-ab12")["turns"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(turns, 2, "the task is recorded into the same session");
}

#[test]
fn last_goes_on_with_the_newest_session_here_over_a_newer_one_elsewhere() {
    let home = Home::new();
    let here = home.path().canonicalize().unwrap();
    home.save_session("1700000000-here", &here.display().to_string(), 1700000000);
    home.save_session("1800000000-else", "/elsewhere/repo", 1800000000);
    let model = Model::start(vec![]);
    let mut command = home.with_model(&model, &["exec", "resume", "--last", "go", "on"]);
    let resume = output(command.current_dir(&here));
    let stderr = text(&resume.stderr);
    assert_eq!(resume.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("ran in"), "{stderr}");
    assert_eq!(
        home.session("1700000000-here")["turns"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        home.session("1800000000-else")["turns"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn last_never_goes_on_with_an_agents_session() {
    // An agent's session goes on only through its parent, though it ran later: here, or
    // elsewhere when nothing ran here (`None`: the two ran here).
    for ran_in in [None, Some("/elsewhere/repo")] {
        let home = Home::new();
        let here = home.path().canonicalize().unwrap();
        let dir = ran_in.map_or_else(|| here.display().to_string(), str::to_string);
        home.save_session("1700000000-main", &dir, 1700000000);
        let agent = serde_json::json!({"id": "1800000000-agent", "created": 1800000000,
            "workspace": dir, "parent": "1700000000-main", "name": "scout"});
        let turns = serde_json::json!([{"goal": "look around", "answer": "Seen.",
            "status": "done", "at": 1800000000}]);
        home.write_session(&agent, &turns);
        let model = Model::start(vec![]);
        let mut command = home.with_model(&model, &["exec", "resume", "--last", "go", "on"]);
        let resume = output(command.current_dir(&here));
        assert_eq!(resume.status.code(), Some(0), "{}", text(&resume.stderr));
        let turns = |id: &str| home.session(id)["turns"].as_array().unwrap().len();
        assert_eq!(
            (turns("1700000000-main"), turns("1800000000-agent")),
            (2, 1),
            "ran in {ran_in:?}"
        );
    }
}

#[test]
fn resuming_a_session_from_elsewhere_says_where_it_ran() {
    let home = Home::new();
    home.save_session("1700000000-cd34", "/elsewhere/repo", 1700000000);
    let resume = home.run_with_key(&["resume", "--last"]);
    // No prompt, and stdin (closed) gives none: it stops before any model.
    assert_eq!(resume.status.code(), Some(3));
    let said = text(&resume.stderr);
    assert!(
        said.contains("session 1700000000-cd34 ran in /elsewhere/repo"),
        "{said}"
    );
}

#[test]
fn a_session_another_llx_has_open_is_not_opened_and_is_left_as_it_was() {
    let home = Home::new();
    let here = home.path().canonicalize().unwrap().display().to_string();
    home.save_session("1700000000-ab12", &here, 1700000000);
    let file = home.path().join("sessions/1700000000-ab12.jsonl");
    let before = std::fs::read_to_string(&file).unwrap();
    // Another process's writer: the lock it holds, as the store takes it.
    let other = std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .unwrap();
    other.lock().unwrap();
    let model = Model::start(vec![]);
    let mut command = home.with_model(&model, &["exec", "resume", "1700000000-ab12", "go on"]);
    let resume = output(command.current_dir(home.path()));
    assert_eq!(resume.status.code(), Some(3), "{}", text(&resume.stderr));
    let said = text(&resume.stderr);
    assert!(
        said.contains("session 1700000000-ab12 is open in another llx: quit it there first"),
        "{said}"
    );
    assert!(model.requests().is_empty(), "no model asked");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    // Once the other lets go, it goes on here.
    drop(other);
    let model = Model::start(vec![]);
    let mut command = home.with_model(&model, &["exec", "resume", "1700000000-ab12", "go on"]);
    let resume = output(command.current_dir(home.path()));
    assert_eq!(resume.status.code(), Some(0), "{}", text(&resume.stderr));
    assert_eq!(
        home.session("1700000000-ab12")["turns"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_list_that_leaves_older_sessions_out_says_how_many_and_where() {
    let home = Home::new();
    for n in 0..30 {
        home.save_session(&format!("17000000{n:02}-ab12"), "", 1_700_000_000 + n);
    }
    let list = home.run(&["sessions"]);
    assert_eq!(text(&list.stderr), "", "nothing is left out");
    home.save_session("1600000000-ab12", "", 1_600_000_000);
    let list = home.run(&["sessions"]);
    // Rows alone on stdout, for a script.
    assert_eq!(text(&list.stdout).lines().count(), 30);
    let stderr = text(&list.stderr);
    assert!(stderr.starts_with("… 1 older session in "), "{stderr}");
}

#[cfg(unix)]
fn follow_while_locked(home: &Home, session_id: &str, stop_at: &str) -> String {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    let file = home.path().join(format!("sessions/{session_id}.jsonl"));
    let holder = std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .unwrap();
    holder.lock().unwrap();
    let mut follow_cmd = home.llx(&["resume", "--follow", session_id]);
    follow_cmd
        .current_dir(home.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut follower = follow_cmd.spawn().unwrap();
    let stdout = follower.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(64);
    let reader_thread = std::thread::Builder::new()
        .name("follow-reader".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                if tx.send(std::mem::take(&mut line)).is_err() {
                    break;
                }
            }
        })
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut streamed = String::new();
    while !streamed.contains(stop_at) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok(line) => streamed.push_str(&line),
            Err(_) => break,
        }
    }
    let _ = follower.kill();
    let _ = follower.wait();
    let _ = reader_thread.join();
    drop(holder);
    streamed
}

#[cfg(unix)]
#[test]
fn sigkill_mid_run_recovers_completed_step_resumes_and_follow_streams_while_locked() {
    use std::process::Stdio;
    use std::time::Duration;

    use crate::common::eventually;
    use crate::common::model::Reply;
    use serde_json::json;

    let home = Home::new();
    let marker = home.path().join("step1.done");
    let model = Model::start(vec![
        Reply::call(
            "bash",
            json!({"command": format!("touch {}", marker.display())}),
        ),
        Reply::call("bash", json!({"command": "sleep 30"})),
    ]);
    let mut cmd = home.with_model(&model, &["exec", "-y", "do two steps"]);
    cmd.current_dir(home.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();

    let sessions_dir = home.path().join("sessions");
    let session_id = eventually(Duration::from_secs(15), Duration::from_millis(50), || {
        if !marker.exists() {
            return None;
        }
        for entry in std::fs::read_dir(&sessions_dir).ok()?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let raw = std::fs::read_to_string(&path).ok()?;
            // Wait specifically for the serialized `step_start` line of step 2 (`sleep 30`), not
            // merely the earlier assistant message carrying the tool call arguments (P2-15).
            let has_step2_start = raw
                .lines()
                .any(|line| line.contains("\"type\":\"step_start\"") && line.contains("sleep 30"));
            if has_step2_start {
                return path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::to_string);
            }
        }
        None
    })
    .expect("session WAL should record step 1 and step 2 start before SIGKILL");

    child.kill().unwrap();
    let _ = child.wait();

    let saved = home.session(&session_id);
    assert_eq!(saved["turns"][0]["status"], "interrupted");
    let steps = saved["turns"][0]["steps"].as_array().unwrap();
    assert!(
        steps
            .iter()
            .any(|s| s["what"] == "bash" && s["failed"] != json!(true)),
        "completed step 1 must survive SIGKILL: {steps:?}"
    );
    assert!(
        steps.iter().any(
            |s| s["detail"].as_str().is_some_and(|d| d.contains("sleep 30"))
                && s["failed"] == json!(true)
        ),
        "in-flight step 2 must be marked failed on SIGKILL: {steps:?}"
    );

    let model2 = Model::start(vec![Reply::done("Recovered cleanly.")]);
    let mut resume_cmd = home.with_model(
        &model2,
        &["exec", "resume", &session_id, "finish after crash"],
    );
    let resumed = output(resume_cmd.current_dir(home.path()));
    assert_eq!(resumed.status.code(), Some(0), "{}", text(&resumed.stderr));
    let resumed_prompt = said(&model2, 0);
    assert!(
        resumed_prompt.contains("may have already run"),
        "{resumed_prompt}"
    );
    assert!(
        resumed_prompt.contains("finish after crash"),
        "{resumed_prompt}"
    );

    let streamed = follow_while_locked(&home, &session_id, "Recovered cleanly.");
    assert!(
        streamed.contains("do two steps") && streamed.contains("Recovered cleanly."),
        "follow must stream WAL events while session is held: {streamed:?}"
    );
}
