use std::sync::Mutex;

use contracts::chat::{Chat, ChatError, Completion, Request};
use serde_json::json;

use crate::agent::{Agent, Status};
use crate::fakes::{Echo, Recorder, calls, done, ok};
use crate::history::Pipeline;

/// A host whose model takes `room` characters of results, less than its catalog says: it refuses
/// a longer conversation. Otherwise it reads on, until it has made `calls` calls.
struct Narrow {
    room: usize,
    calls: usize,
    /// The characters of each request, and whether it was refused.
    asked: Mutex<Vec<(usize, bool)>>,
}

impl Chat for Narrow {
    #[expect(
        clippy::unwrap_in_result,
        reason = "a test's fake: a poisoned lock fails the test"
    )]
    fn complete(&self, request: Request) -> Result<Completion, ChatError> {
        let texts = crate::fakes::tool_results(request.conversation);
        let size = texts.iter().map(String::len).sum();
        let mut asked = self.asked.lock().unwrap();
        asked.push((size, size > self.room));
        if size > self.room {
            return Err(ChatError::TooLong("maximum context length".into()));
        }
        let answered = asked.iter().filter(|(_, refused)| !refused).count();
        Ok(match answered > self.calls {
            true => done("Read."),
            false => calls("echo", json!({"at": answered})),
        })
    }
}

fn read_on(chat: &Narrow) -> Status {
    let text = "word ".repeat(4_000);
    let echo = Echo::new((0..20).map(|at| ok(&format!("{at} {text}"))).collect());
    let recorder = Recorder::default();
    Agent {
        chat,
        tools: &[&echo],
        context: "",
        max_turns: 40,
        observer: &recorder,
        schema: None,
        inbox: None,
        window: 1_000_000,
        model: String::new(),
        strategy: &Pipeline::default(),
        advisor: None,
        hooks: None,
    }
    .run(None, "Read them", &[])
    .status
}

#[test]
fn a_conversation_the_host_finds_too_long_is_shortened_and_asked_again() {
    // The catalog says a million tokens, this host takes far fewer: a refusal is how it is known.
    let chat = Narrow {
        room: 130_000,
        calls: 12,
        asked: Mutex::default(),
    };
    assert_eq!(read_on(&chat), Status::Done);
    let asked = chat.asked.into_inner().unwrap();
    let refused = asked.iter().filter(|(_, refused)| *refused).count();
    assert!((1..=4).contains(&refused), "{asked:?}");
}

#[test]
fn a_conversation_that_cannot_be_made_short_enough_ends_with_what_the_host_said() {
    let chat = Narrow {
        room: 100,
        calls: 12,
        asked: Mutex::default(),
    };
    assert_eq!(
        read_on(&chat),
        Status::Error("maximum context length".into())
    );
    let asked = chat.asked.into_inner().unwrap();
    assert!(asked.len() < 8, "given up on soon: {asked:?}");
}
