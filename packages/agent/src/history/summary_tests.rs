use std::collections::HashSet;
use std::sync::Mutex;

use contracts::chat::{Message, ToolCall};
use serde_json::json;

use super::*;
use crate::history::Desk;

/// A model that answers from a script, and what it was asked last, each time.
struct Scripted(Mutex<Vec<Told>>, Mutex<Vec<String>>);

impl Scripted {
    fn new(mut answers: Vec<Told>) -> Self {
        answers.reverse();
        Self(Mutex::new(answers), Mutex::default())
    }
}

impl Teller for Scripted {
    fn tell(&self, asked: &[Message]) -> Told {
        let Some(Message::User(question)) = asked.last() else {
            panic!("the question is the last: {asked:?}")
        };
        self.1.lock().unwrap().push(question.clone());
        self.0.lock().unwrap().pop().expect("not asked again")
    }
}

fn note() -> Told {
    Told::Words("The parser is mended, its tests pass. Next: the printer. ".repeat(6))
}

/// A goal, two steps before place 6 and one after.
fn worked() -> Conversation {
    let mut conversation = Conversation::new("rules");
    conversation.push(Message::User("Goal: mend it".into()));
    for id in ["a", "b", "c"] {
        conversation.push(Message::Assistant {
            text: None,
            calls: vec![ToolCall {
                id: id.into(),
                name: "shell".into(),
                arguments: json!({"command": format!("cat {id}")}),
            }],
            carried: vec![],
        });
        conversation.result(id, "text");
    }
    conversation
}

/// `model` asked to sum up all but the last step: how many calls went, and the conversation after.
fn summed(model: &Scripted) -> (usize, Conversation) {
    let desk = Desk::default();
    let frame = Frame {
        target: 0,
        theirs: 0,
        ratio: 1.0,
        tail: 6,
        kept: HashSet::new(),
        least: 0,
        pressed: false,
        desk: &desk,
    };
    let mut conversation = worked();
    let went = run(&mut conversation, &frame, model, 100);
    conversation.tell_gone(6, 0);
    (went, conversation)
}

#[test]
fn the_note_stands_for_what_went_and_the_question_is_not_kept() {
    let model = Scripted::new(vec![note()]);
    let (went, conversation) = summed(&model);
    assert_eq!(went, 2);
    let messages = conversation.messages();
    assert_eq!(messages.len(), 5);
    assert!(matches!(&messages[2], Message::User(said)
        if said.starts_with("<summary>\nThe parser is mended") && said.contains("</summary>")));
    let asked = model.1.into_inner().unwrap();
    assert!(asked[0].contains("at most 100 words"), "{asked:?}");
}

#[test]
fn a_model_that_answers_what_waited_or_calls_a_tool_is_asked_once_more() {
    for first in [Told::Words("13 lines say so.".into()), Told::Nothing] {
        let model = Scripted::new(vec![first, note()]);
        assert_eq!(summed(&model).0, 2);
        let asked = model.1.into_inner().unwrap();
        assert!(
            asked[1].contains("replied to this once already"),
            "{asked:?}"
        );
    }
}

#[test]
fn where_no_note_comes_the_conversation_stays_as_it_was() {
    for answers in [
        vec![Told::Nothing, Told::Words("No.".into())],
        vec![Told::Unreached],
    ] {
        let (went, conversation) = summed(&Scripted::new(answers));
        assert_eq!(went, 0);
        assert_eq!(conversation.messages(), worked().messages());
    }
}

#[test]
fn a_summary_takes_less_of_a_small_window() {
    assert_eq!(words(13_000), 325);
    assert_eq!(words(1_000), FEWEST_WORDS);
    assert_eq!(words(900_000), MOST_WORDS);
}

fn shelve_to(path: &'static str) -> Desk {
    Desk {
        shelve: Box::new(move |prev, text| {
            let lines = prev.map_or(0, |s| s.lines) + text.matches('\n').count();
            Some(crate::history::Shelf {
                file: path.to_string(),
                lines,
            })
        }),
        ..Desk::default()
    }
}

fn push_step(conv: &mut Conversation, id: &str) {
    conv.push(Message::Assistant {
        text: Some(format!("step {id} {}", "a".repeat(300))),
        calls: vec![ToolCall {
            id: id.into(),
            name: "echo".into(),
            arguments: json!({"cmd": format!("run {id}")}),
        }],
        carried: vec![],
    });
    conv.result(id, &"output ".repeat(150));
}

fn resumed_summarized() -> Conversation {
    use crate::conversation::{prior_snapshots, restore_with_prior, snapshot_meta};
    use crate::history::{Choice, Limits, Pipeline, Strategy as _, Way};

    let mut conv = Conversation::new("rules");
    conv.push(Message::User("Goal: build feature".into()));
    for id in ["s1", "s2", "s3", "s4"] {
        push_step(&mut conv, id);
    }
    let pipe = Pipeline::default()
        .at(shelve_to("/shelf/run-1.md"))
        .choosing(Box::new(|| Choice {
            way: Way::Summary,
            ..Choice::default()
        }));
    let summary_text = "Prior summary: parser fixed and verified. ".repeat(6);
    pipe.prepare(
        &mut conv,
        Limits {
            ceiling: 200,
            limit: 50_000,
        },
        1.0,
        &Scripted::new(vec![Told::Words(summary_text)]),
    );
    assert!(conv.told().contains("Prior summary: parser fixed"));
    assert!(conv.told().contains("/shelf/run-1.md"));
    let (places, next_place) = conv.places();
    let (_, note_index) = snapshot_meta(&conv);
    let prior = prior_snapshots(&conv);
    assert!(note_index.is_some());
    let mut restored = restore_with_prior(
        conv.messages().to_vec(),
        &places,
        next_place,
        note_index,
        &prior,
        "interrupted",
    );
    for id in ["s5", "s6", "s7", "s8"] {
        push_step(&mut restored, id);
    }
    restored
}

#[test]
fn resumed_compaction_preserves_prior_summary_and_shelf_across_trim_and_summary() {
    use crate::history::{Choice, Limits, Pipeline, Strategy as _, Way};

    let limits = Limits {
        ceiling: 200,
        limit: 50_000,
    };

    // 1. Post-resume `Trim`: preserves prior `<summary>` AND `/shelf/run-1.md`.
    let mut after_trim = resumed_summarized();
    let pipe_trim = Pipeline::default()
        .at(shelve_to("/shelf/run-2.md"))
        .choosing(Box::new(|| Choice {
            way: Way::Trim,
            ..Choice::default()
        }));
    pipe_trim.prepare(&mut after_trim, limits, 1.0, &Scripted::new(vec![]));
    let trim_note = after_trim.told();
    assert!(
        trim_note.contains("Prior summary: parser fixed") && trim_note.contains("/shelf/run-1.md"),
        "post-resume Trim must preserve prior summary and shelf: {trim_note}"
    );

    // 2. Post-resume `Summary` when model is unreached: prior summary & shelf survive.
    let mut after_unreached = resumed_summarized();
    let pipe_sum = Pipeline::default()
        .at(shelve_to("/shelf/run-3.md"))
        .choosing(Box::new(|| Choice {
            way: Way::Summary,
            ..Choice::default()
        }));
    pipe_sum.prepare(
        &mut after_unreached,
        limits,
        1.0,
        &Scripted::new(vec![Told::Unreached]),
    );
    let unreached_note = after_unreached.told();
    assert!(
        unreached_note.contains("Prior summary: parser fixed")
            && unreached_note.contains("/shelf/run-1.md"),
        "failed post-resume Summary must keep prior summary and shelf: {unreached_note}"
    );

    // 3. Post-resume `Summary` returning a new summary: new summary replaces old, old shelf kept.
    let mut after_new_sum = resumed_summarized();
    let fresh = "Fresh unified summary covering both sessions cleanly. ".repeat(6);
    pipe_sum.prepare(
        &mut after_new_sum,
        limits,
        1.0,
        &Scripted::new(vec![Told::Words(fresh)]),
    );
    let new_note = after_new_sum.told();
    assert!(
        new_note.contains("Fresh unified summary") && new_note.contains("/shelf/run-1.md"),
        "new post-resume Summary must carry forward prior shelf reference: {new_note}"
    );
}

#[test]
fn repeated_resume_and_compaction_cycles_keep_note_bounded() {
    use crate::conversation::{prior_snapshots, restore_with_prior, snapshot_meta};
    use crate::history::{Choice, Limits, Pipeline, Strategy as _, Way};

    let shelves = [
        "/shelf/cycle-1.md",
        "/shelf/cycle-2.md",
        "/shelf/cycle-3.md",
        "/shelf/cycle-4.md",
        "/shelf/cycle-5.md",
    ];
    let limits = Limits {
        ceiling: 400,
        limit: 50_000,
    };
    let mut conv = Conversation::new("rules");
    conv.push(Message::User("Goal: long multi-resume task".into()));

    for (cycle, shelf) in shelves.iter().enumerate() {
        for j in 0..4 {
            push_step(&mut conv, &format!("c{cycle}_{j}"));
        }
        let way = if cycle == 0 { Way::Summary } else { Way::Trim };
        let pipe = Pipeline::default()
            .at(shelve_to(shelf))
            .choosing(Box::new(move || Choice {
                way,
                ..Choice::default()
            }));
        let replies = if cycle == 0 {
            vec![Told::Words(
                "Summary of cycle zero work that must remain intact. ".repeat(6),
            )]
        } else {
            vec![]
        };
        pipe.prepare(&mut conv, limits, 1.0, &Scripted::new(replies));

        let (places, next_place) = conv.places();
        let (_, note_index) = snapshot_meta(&conv);
        let prior = prior_snapshots(&conv);
        assert!(note_index.is_some());
        conv = restore_with_prior(
            conv.messages().to_vec(),
            &places,
            next_place,
            note_index,
            &prior,
            "interrupted",
        );
    }

    let note = conv.told();
    assert_eq!(
        note.matches("<taken_out>").count(),
        1,
        "multiple resume+compaction cycles must merge into ONE <taken_out> block: {note}"
    );
    assert_eq!(
        note.matches("<summary>").count(),
        1,
        "summary must appear once across resume cycles: {note}"
    );
    assert!(
        note.len() <= 3_000,
        "merged compaction note must stay bounded by token budget (got {} bytes): {note}",
        note.len()
    );
    assert!(note.contains("/shelf/cycle-5.md"));
    assert!(note.contains("/shelf/cycle-4.md"));
    assert!(
        !note.contains("/shelf/cycle-1.md"),
        "oldest stale shelf paths must not accumulate unboundedly: {note}"
    );
    assert!(
        note.contains("The recent text is in /shelf/cycle-5.md"),
        "after older shelves are evicted, note must not claim 'None of it is lost': {note}"
    );
    // Verify EVERY restored prior output range explicitly names `/shelf/cycle-4.md` (not
    // masquerading as a line range in `/shelf/cycle-5.md`) and ZERO evicted cycle ranges survive.
    let prior_ranges: Vec<&str> = note
        .lines()
        .filter(|line| line.starts_with("- ") && line.contains(" (in "))
        .collect();
    assert!(
        prior_ranges
            .iter()
            .all(|line| line.ends_with(" (in /shelf/cycle-4.md)")),
        "every restored prior range must point explicitly to /shelf/cycle-4.md: {note}"
    );
}

#[test]
fn restored_output_line_ranges_explicitly_tag_prior_shelf_after_resume() {
    use crate::conversation::{prior_snapshots, restore_with_prior, snapshot_meta};
    use crate::history::{Choice, Limits, Pipeline, Strategy as _, Way};

    let desk_named = |path: &'static str| Desk {
        titles: Box::new(|call| call.arguments["cmd"].as_str().unwrap_or("cmd").to_string()),
        ..shelve_to(path)
    };
    let limits = Limits {
        ceiling: 2_000,
        limit: 50_000,
    };
    let mut conv = Conversation::new("rules");
    conv.push(Message::User("Goal: check shelf ranges".into()));
    for id in ["alpha", "beta", "gamma", "a4", "a5", "a6"] {
        push_step(&mut conv, id);
    }
    let pipe1 = Pipeline::default()
        .at(desk_named("/shelf/first.log"))
        .choosing(Box::new(|| Choice {
            way: Way::Trim,
            ..Choice::default()
        }));
    pipe1.prepare(&mut conv, limits, 1.0, &Scripted::new(vec![]));
    let (places, next_place) = conv.places();
    let (_, note_index) = snapshot_meta(&conv);
    let prior = prior_snapshots(&conv);

    let mut resumed = restore_with_prior(
        conv.messages().to_vec(),
        &places,
        next_place,
        note_index,
        &prior,
        "interrupted",
    );
    for id in ["delta", "epsilon", "zeta", "d4", "d5", "d6"] {
        push_step(&mut resumed, id);
    }
    let pipe2 = Pipeline::default()
        .at(desk_named("/shelf/second.log"))
        .choosing(Box::new(|| Choice {
            way: Way::Trim,
            ..Choice::default()
        }));
    pipe2.prepare(&mut resumed, limits, 1.0, &Scripted::new(vec![]));
    let note = resumed.told();
    assert!(
        note.lines()
            .any(|l| l.starts_with("- run ") && l.ends_with(" (in /shelf/first.log)")),
        "prior output range must explicitly tag /shelf/first.log: {note}"
    );
    assert!(
        note.lines()
            .any(|l| l.starts_with("- run ") && !l.contains("(in /shelf/first.log)")),
        "current output range must refer to /shelf/second.log without prior tag: {note}"
    );
}
