use contracts::chat::{Chat, ChatError, Completion, Message, Request, Usage};
use contracts::tool::{Tool, ToolError};
use serde_json::json;

use super::*;
use crate::agent::Status;
use crate::fakes::{Echo, Recorder, Scripted, calls, done, ok, tool_results, users};

fn agent<'a>(
    chat: &'a dyn Chat,
    tools: &'a [&'a dyn Tool],
    observer: &'a Recorder,
    max_turns: usize,
) -> Agent<'a> {
    Agent {
        max_turns,
        observer,
        ..crate::fakes::agent(chat, tools)
    }
}

#[test]
fn a_reply_with_nothing_in_it_is_no_answer_and_the_model_is_asked_to_go_on() {
    // A host's hiccup, or a model that stopped after thinking: taken for the answer, the task
    // ends with its work undone and nothing said.
    let thought = Completion {
        thought: Some("The bug is in b.rs, so I should patch it.".into()),
        ..Completion::default()
    };
    let chat = Scripted::new(vec![Completion::default(), thought, done("Fixed.")]);
    let recorder = Recorder::default();
    let run = agent(&chat, &[], &recorder, 9).run(None, "Fix it", &[]);
    assert_eq!((run.status, run.answer.as_str()), (Status::Done, "Fixed."));
    let said = users(run.conversation.messages());
    assert_eq!(said, ["Goal: Fix it", EMPTY, EMPTY_THINKING]);
    // What it had thought is kept as its words: a host drops a reasoning a message follows.
    let kept = run.conversation.messages().iter().any(|message| {
        matches!(message, Message::Assistant { text: Some(text), .. } if text.contains("b.rs"))
    });
    assert!(kept);
}

#[test]
fn replies_with_nothing_in_them_end_the_task_with_an_error_in_the_end() {
    let chat = Scripted::new(vec![Completion::default(); 20]);
    let recorder = Recorder::default();
    let run = agent(&chat, &[], &recorder, 20).run(None, "Fix it", &[]);
    let Status::Error(why) = &run.status else {
        panic!("{:?}", run.status);
    };
    assert!(why.contains("nothing in them 4 times in a row"), "{why}");
    // On the last turn too: an empty answer is not one.
    let chat = Scripted::new(vec![Completion::default()]);
    let run = agent(&chat, &[], &recorder, 1).run(None, "Fix it", &[]);
    assert_eq!(run.status, Status::Exhausted);
}

#[test]
fn a_model_that_declines_is_asked_again_and_ends_the_task_in_its_own_words() {
    let declined = Completion {
        refusal: Some("I can't help with that.".into()),
        ..Completion::default()
    };
    let recorder = Recorder::default();
    // A refusal is often one reply's alone.
    let chat = Scripted::new(vec![declined.clone(), done("Fixed.")]);
    let run = agent(&chat, &[], &recorder, 9).run(None, "Fix it", &[]);
    assert_eq!((run.status, run.answer.as_str()), (Status::Done, "Fixed."));
    let chat = Scripted::new(vec![declined; 20]);
    let run = agent(&chat, &[], &recorder, 20).run(None, "Fix it", &[]);
    assert_eq!(
        run.status,
        Status::Error("the model declined to answer: I can't help with that.".into())
    );
    assert_eq!(run.spend.calls, 4);
}

#[test]
fn words_that_end_in_a_refusal_are_no_answer() {
    // The bug: taken for one, the task ended well with half a sentence, and nobody read why.
    let declined = Completion {
        refusal: Some("I can't help with that.".into()),
        ..done("First, open the")
    };
    let recorder = Recorder::default();
    let chat = Scripted::new(vec![declined.clone(), done("Fixed.")]);
    let run = agent(&chat, &[], &recorder, 9).run(None, "Fix it", &[]);
    assert_eq!((run.status, run.answer.as_str()), (Status::Done, "Fixed."));
    assert_eq!(
        users(run.conversation.messages()),
        ["Goal: Fix it", DECLINED]
    );
    let said = "said First, open the".to_string();
    assert!(recorder.events().contains(&said));
    let chat = Scripted::new(vec![declined; 20]);
    let run = agent(&chat, &[], &recorder, 20).run(None, "Fix it", &[]);
    assert_eq!(
        run.status,
        Status::Error("the model declined to answer: I can't help with that.".into())
    );
}

#[test]
fn the_same_call_with_the_same_result_is_said_to_be_so_and_ends_the_task_when_it_goes_on() {
    let same = || calls("echo", json!({"command": "ls"}));
    let chat = Scripted::new((0..50).map(|_| same()).collect());
    let echo = Echo::new((0..50).map(|_| ok("a.rs")).collect());
    let recorder = Recorder::default();
    let run = agent(&chat, &[&echo], &recorder, 50).run(None, "Look", &[]);
    let Status::Error(why) = &run.status else {
        panic!("{:?}", run.status);
    };
    assert!(why.contains("the same call 32 times in a row"), "{why}");
    let results = tool_results(run.conversation.messages());
    assert_eq!(results.len(), 32);
    let noted: Vec<usize> = (results.iter().enumerate())
        .filter(|(_, result)| result.as_str() != "a.rs")
        .map(|(at, _)| at + 1)
        .collect();
    assert_eq!(
        noted,
        [4, 8, 12, 16, 20, 24, 28],
        "said with the result, now and then"
    );
    assert!(results[3].starts_with("a.rs\n"), "{}", results[3]);
    assert!(results[3].contains("4 times in a row"), "{}", results[3]);
}

#[test]
fn a_wait_for_what_takes_long_is_not_ended_for_its_same_results() {
    // A check of something slow, asked again every minute or so, says the same until it is done.
    let wait = || calls("echo", json!({"command": "sleep 60; ls out"}));
    let chat = Scripted::new((0..25).map(|_| wait()).chain([done("Ready.")]).collect());
    let nothing = (0..24).map(|_| ok("no such file"));
    let echo = Echo::new(nothing.chain([ok("out")]).collect());
    let recorder = Recorder::default();
    let run = agent(&chat, &[&echo], &recorder, 50).run(None, "Wait for it", &[]);
    assert_eq!(run.status, Status::Done);
}

#[test]
fn calls_that_change_or_come_back_with_something_else_are_no_loop() {
    // A check run again after each change, a log read as it grows, a call that fails otherwise.
    let turns = |at: usize| {
        let command = if at.is_multiple_of(3) { "test" } else { "log" };
        calls("echo", json!({"command": command}))
    };
    let chat = Scripted::new((0..30).map(turns).chain([done("Done.")]).collect());
    let echo = Echo::new(
        (0..30)
            .map(|at| match at {
                29 => Err(ToolError::Failed("line 28".into())),
                _ => ok(&format!("line {}", at / 3)),
            })
            .collect(),
    );
    let recorder = Recorder::default();
    let run = agent(&chat, &[&echo], &recorder, 50).run(None, "Watch", &[]);
    assert_eq!(run.status, Status::Done);
    let results = tool_results(run.conversation.messages());
    assert!(
        results
            .iter()
            .all(|result| result.starts_with("line") && !result.contains("row"))
    );
    assert_eq!(run.spend.output_tokens, Usage::default().output_tokens);
}

/// A model stopped by the person after it wrote `0`.
struct Stopped(&'static str);

impl Chat for Stopped {
    fn complete(&self, _: Request) -> Result<Completion, ChatError> {
        Err(ChatError::Stopped {
            why: "the person stopped the task".into(),
            said: self.0.into(),
        })
    }
}

#[test]
fn what_the_person_read_of_a_reply_they_stopped_is_the_models_to_read_too() {
    // They stopped it for what it said: "no, the other file" means nothing to a model that does
    // not know what it was saying.
    let recorder = Recorder::default();
    let run = agent(&Stopped("I will change a.rs "), &[], &recorder, 9).run(None, "Fix it", &[]);
    assert_eq!(
        run.status,
        Status::Error("the person stopped the task".into())
    );
    let messages = run.conversation.messages();
    let [
        ..,
        Message::Assistant {
            text: Some(text), ..
        },
        Message::User(note),
    ] = messages
    else {
        panic!("{messages:?}");
    };
    assert_eq!(
        (text.as_str(), note.as_str()),
        ("I will change a.rs", STOPPED_THERE)
    );
    let run = agent(&Stopped(" "), &[], &recorder, 9).run(None, "Fix it", &[]);
    assert_eq!(
        run.conversation.messages().len(),
        2,
        "nothing said, nothing kept"
    );
}
