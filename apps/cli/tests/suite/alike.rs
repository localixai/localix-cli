//! Sessions open alike, word for word, so a host's prompt cache that one made warm the next reads
//! (C4): only what a session finds of its own differs, and it comes last, right before the goal.

use serde_json::Value;

use crate::common::home::Home;
use crate::common::model::{Model, Reply};

/// A workspace that is a repository with instructions, one commit in it.
fn workspace() -> Home {
    let home = Home::new();
    std::fs::write(home.path().join("AGENTS.md"), "Say it plainly.\n").unwrap();
    std::fs::write(home.path().join("a.txt"), "one\n").unwrap();
    git(&home, &["init", "-q", "-b", "main"]);
    // llx's own files are here too, as they are in no one's repository, and a session's appears while
    // git looks: they are kept from what it says.
    let exclude = home.path().join(".git/info/exclude");
    std::fs::write(exclude, "/config/\n/sessions/\n").unwrap();
    commit(&home, "The first commit");
    home
}

fn git(home: &Home, args: &[&str]) {
    let mut git = home.command("git");
    git.args(["-c", "user.name=t", "-c", "user.email=t@t"]);
    let ran = home.exec_command(
        {
            git.args(args);
            git
        },
        "",
    );
    assert!(ran.status.success(), "{args:?}: {ran:?}");
}

fn commit(home: &Home, message: &str) {
    git(home, &["add", "AGENTS.md", "a.txt"]);
    git(home, &["commit", "-q", "-m", message]);
}

#[test]
fn a_second_session_asks_for_the_same_prompt_byte_for_byte() {
    let home = workspace();
    let model = Model::start(vec![Reply::done("Hello."), Reply::done("Hello.")]);
    home.exec(&model, &["exec", "-y", "hi"], "");
    home.exec(&model, &["exec", "-y", "hi"], "");
    let requests = model.requests();
    let sent: Vec<String> = requests.iter().map(Value::to_string).collect();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
}

#[test]
fn a_session_after_a_commit_in_another_mode_differs_in_what_is_its_own_alone() {
    let home = workspace();
    let model = Model::start(vec![Reply::done("Hello."), Reply::done("Fixed.")]);
    home.exec(&model, &["exec", "-y", "hi"], "");
    std::fs::write(home.path().join("a.txt"), "two\n").unwrap();
    commit(&home, "The second commit");
    std::fs::write(home.path().join("a.txt"), "three\n").unwrap();
    home.exec(&model, &["exec", "--mode", "plan", "look at a.txt"], "");
    let requests = model.requests();
    let (first, later) = (&requests[0], &requests[1]);
    // The rules, the tools and the instructions: what costs the most is read from the cache.
    assert_eq!(first["session_id"], later["session_id"]);
    assert_eq!(first["tools"].to_string(), later["tools"].to_string());
    let said = |request: &Value, at: usize| request["messages"][at].to_string();
    for at in [0, 1] {
        assert_eq!(said(first, at), said(later, at));
    }
    assert!(said(later, 1).contains("Say it plainly."));
    // Then its own: where it is, how it works, what it found there; and the goal.
    let own = said(later, 2);
    assert!(
        own.contains("The second commit") && own.contains("plan"),
        "{own}"
    );
    assert!(said(later, 3).contains("look at a.txt"));
}
