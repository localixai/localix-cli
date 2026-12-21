use std::sync::Mutex;

use contracts::advice::Advisor;
use contracts::catalog::Effort;
use contracts::chat::Message;
use contracts::tool::Tool;

use super::super::Agent;
use crate::fakes::{Echo, Keep, Scripted, Silent, calls, done, ok};

/// An advisor that says what it was set to, and writes down what it was asked.
#[derive(Default)]
struct Told {
    level: Option<Effort>,
    asked: Mutex<Vec<String>>,
}

impl Advisor for Told {
    fn level(&self, goal: &str) -> Option<Effort> {
        self.asked.lock().unwrap().push(goal.into());
        self.level
    }
}

fn agent<'a>(
    chat: &'a Scripted,
    tools: &'a [&'a dyn Tool],
    advisor: Option<&'a dyn Advisor>,
    max_turns: usize,
) -> Agent<'a> {
    Agent {
        chat,
        tools,
        context: "",
        max_turns,
        observer: &Silent,
        schema: None,
        inbox: None,
        window: 0,
        model: String::new(),
        strategy: &Keep,
        advisor,
        hooks: None,
    }
}

fn sent(chat: &Scripted) -> Vec<(Vec<Message>, Option<Effort>)> {
    chat.sent.lock().unwrap().clone()
}

#[test]
fn an_advisor_with_nothing_to_say_changes_no_request() {
    let script = || Scripted::new(vec![calls("echo", serde_json::json!({})), done("Done.")]);
    let (alone, advised) = (script(), script());
    let (echo, again) = (Echo::new(vec![ok("ran")]), Echo::new(vec![ok("ran")]));
    agent(&alone, &[&echo], None, 5).run(None, "Do it", &[]);
    let quiet = Told::default();
    agent(&advised, &[&again], Some(&quiet), 5).run(None, "Do it", &[]);
    assert_eq!(sent(&alone), sent(&advised));
    // An answer is never judged: the task ends with it.
    assert_eq!(quiet.asked.lock().unwrap().as_slice(), ["Do it"]);
}

#[test]
fn a_fresh_conversation_thinks_at_the_level_chosen_and_one_that_goes_on_is_not_asked() {
    let chat = Scripted::new(vec![done("One."), done("Two.")]);
    let low = Told {
        level: Some(Effort::Low),
        ..Told::default()
    };
    let run = agent(&chat, &[], Some(&low), 5).run(None, "First", &[]);
    // A follow-up or a fork goes on at its level: the cache stays whole.
    let high = Told {
        level: Some(Effort::High),
        ..Told::default()
    };
    agent(&chat, &[], Some(&high), 5).run(Some(run.conversation), "Second", &[]);
    let levels: Vec<_> = sent(&chat).into_iter().map(|(_, effort)| effort).collect();
    assert_eq!(levels, [Some(Effort::Low), Some(Effort::Low)]);
    assert_eq!(low.asked.lock().unwrap().as_slice(), ["First"]);
    assert!(high.asked.lock().unwrap().is_empty());
}
