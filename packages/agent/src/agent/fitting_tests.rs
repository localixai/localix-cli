use std::sync::Mutex;

use contracts::chat::{Chat, ChatError, Completion, Request};
use contracts::tool::{Media, Seen, ToolOutput};
use serde_json::json;

use crate::agent::{Agent, Status};
use crate::fakes::{Echo, Scripted, agent, calls, done, ok};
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
    Agent {
        max_turns: 40,
        window: 1_000_000,
        strategy: &Pipeline::default(),
        ..agent(chat, &[&echo])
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

/// A host that takes `most` things shown by calls in a request, and refuses one with more.
struct Seeing {
    most: usize,
    script: Scripted,
    /// How many each request held.
    asked: Mutex<Vec<usize>>,
}

impl Chat for Seeing {
    #[expect(
        clippy::unwrap_in_result,
        reason = "a test's fake: a poisoned lock fails the test"
    )]
    fn complete(&self, request: Request) -> Result<Completion, ChatError> {
        let held = (request.conversation.iter())
            .map(|message| message.seen().len())
            .sum();
        self.asked.lock().unwrap().push(held);
        match held > self.most {
            true => Err(ChatError::Refused("could not process image".into())),
            false => self.script.complete(request),
        }
    }
}

/// A run of three calls, each showing two PDFs, on a host that takes `most`: how many each request
/// held, and what the model was told by the end.
fn shown(most: usize) -> (Vec<usize>, Vec<String>) {
    let pdf = |at: usize| Seen {
        name: format!("PDF {at}"),
        media: Media::Pdf("JVBERi0=".into()),
    };
    let two = || {
        let words = ok("two PDFs").unwrap();
        Ok(ToolOutput {
            seen: vec![pdf(1), pdf(2)],
            ..words
        })
    };
    let echo = Echo::new(vec![two(), two(), two()]);
    let call = || calls("echo", json!({}));
    let chat = Seeing {
        most,
        script: Scripted::new(vec![call(), call(), call(), done("Read.")]),
        asked: Mutex::default(),
    };
    let run = Agent {
        max_turns: 10,
        ..agent(&chat, &[&echo])
    }
    .run(None, "Read them", &[]);
    assert_eq!((run.status, run.answer.as_str()), (Status::Done, "Read."));
    let told = crate::fakes::tool_results(run.conversation.messages());
    (chat.asked.into_inner().unwrap(), told)
}

#[test]
fn a_host_that_refuses_what_calls_showed_is_asked_again_with_less_of_it() {
    // It takes four: the older go, and what the last call showed is still seen.
    let (asked, told) = shown(4);
    assert_eq!(asked, [0, 2, 4, 6, 2]);
    assert!(
        told[0].contains("let go") && !told[2].contains("let go"),
        "{told:?}"
    );
    // It takes none: the model is told why it does not see what the words name.
    let (asked, told) = shown(0);
    assert_eq!(asked, [0, 2, 0, 2, 0, 2, 0]);
    assert!(told.iter().all(|told| told.contains("refused")), "{told:?}");
}

#[test]
fn a_refusal_with_nothing_to_let_go_of_ends_the_task() {
    struct Never;
    impl Chat for Never {
        fn complete(&self, _: Request) -> Result<Completion, ChatError> {
            Err(ChatError::Refused("no such model".into()))
        }
    }
    let run = agent(&Never, &[]).run(None, "Read it", &[]);
    assert!(matches!(run.status, Status::Error(_)), "{:?}", run.status);
}

#[test]
fn failed_compaction_snapshot_does_not_append_rewritten_prefix() {
    use crate::observer::Observer;
    use contracts::chat::{Message, Words};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct NoWords;
    impl Words for NoWords {
        fn more(&self, _: &str) {}
        fn thought(&self, _: &str) {}
        fn again(&self) {}
    }

    struct FailSnapshotObserver {
        fail_snapshot: AtomicBool,
        appended_after_fail: AtomicUsize,
        snapshot_failed: AtomicBool,
    }
    impl Observer for FailSnapshotObserver {
        fn words(&self) -> &dyn Words {
            &NoWords
        }
        fn appended(&self, _: &Message) -> bool {
            if self.snapshot_failed.load(Ordering::SeqCst) {
                self.appended_after_fail.fetch_add(1, Ordering::SeqCst);
            }
            true
        }
        fn compacted(
            &self,
            _: &[Message],
            _: &[usize],
            _: usize,
            _: Option<usize>,
            _: Option<usize>,
        ) -> bool {
            if self.fail_snapshot.load(Ordering::SeqCst) {
                self.snapshot_failed.store(true, Ordering::SeqCst);
                return false;
            }
            true
        }
    }

    let obs = FailSnapshotObserver {
        fail_snapshot: AtomicBool::new(true),
        appended_after_fail: AtomicUsize::new(0),
        snapshot_failed: AtomicBool::new(false),
    };
    let text = "word ".repeat(4_000);
    let echo = Echo::new((0..20).map(|at| ok(&format!("{at} {text}"))).collect());
    let chat = Narrow {
        room: 130_000,
        calls: 12,
        asked: Mutex::default(),
    };
    let run = Agent {
        max_turns: 30,
        window: 1_000_000,
        strategy: &Pipeline::default(),
        observer: &obs,
        ..agent(&chat, &[&echo])
    }
    .run(None, "Read them", &[]);
    assert_eq!(run.status, Status::Done);
    assert!(obs.snapshot_failed.load(Ordering::SeqCst));
    // After snapshot failure, `persisted` must stay behind `messages().len()` so commit triggers
    // recovery, while `synced` did not re-append the entire rewritten prefix from index 0.
    assert!(run.conversation.persisted() < run.conversation.messages().len());
    assert!(
        obs.appended_after_fail.load(Ordering::SeqCst) < run.conversation.messages().len(),
        "must not re-append the rewritten prefix after failed compaction snapshot"
    );
}
