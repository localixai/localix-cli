use std::time::{Duration, Instant};

use protocol::{Event, Writing};

use super::*;
use crate::test_support::{Term, call, ctrl, done, in_session, ran, result, task_ended};

/// A tall window, so nothing scrolls away and the whole transcript can be read.
fn app() -> App {
    App::new(60, 120, vec![])
}

fn more(text: &str) -> Event {
    Event::Writing(Writing::More(text.into()))
}

/// `events` in the lane shown, frames drawn after each until its words are shown (they are
/// shown at a pace); what the window shows at the end.
fn shown(events: &[Event]) -> String {
    let mut app = app();
    let mut term = Term::new(&app);
    let mut now = Instant::now();
    for event in events {
        app.event(event.clone(), now);
        for _ in 0..6 {
            now += Duration::from_millis(100);
            term.draw(&mut app, now);
        }
    }
    term.contents()
}

const ANSWER: &str = "Hash maps hash the key.\n\nThe hash picks a bucket.\n\n- one\n- two";

#[test]
fn the_first_words_show_over_the_working_line_while_the_model_writes() {
    let mut app = app();
    let mut term = Term::new(&app);
    let now = Instant::now();
    app.event(Event::TaskStarted("explain".into()), now);
    app.event(more("Hash maps "), now);
    let screen = term.draw(&mut app, now);
    let words = screen.find("Hash maps").expect(&screen);
    let working = screen.find("Working").expect(&screen);
    assert!(words < working, "{screen}");
    assert!(screen.contains("❯"), "the composer stays: {screen}");
}

#[test]
fn a_streamed_answer_leaves_the_screen_as_one_said_whole() {
    let pieces: Vec<Event> = (ANSWER.split_inclusive(' ')).map(more).collect();
    let mut streamed = vec![Event::TaskStarted("explain".into())];
    streamed.extend(pieces);
    streamed.extend([
        Event::Writing(Writing::Over),
        Event::Spent(10),
        Event::Answer(ANSWER.into()),
        task_ended("done", 1000),
    ]);
    let whole = [
        Event::TaskStarted("explain".into()),
        Event::Answer(ANSWER.into()),
        task_ended("done", 1000),
    ];
    assert_eq!(shown(&streamed), shown(&whole));
}

#[test]
fn words_written_before_a_call_end_where_said_words_do() {
    let label = ran("ls");
    let streamed = [
        Event::TaskStarted("look".into()),
        more("Looking at the "),
        more("files first."),
        Event::Writing(Writing::Over),
        Event::Note("cache missed".into()),
        Event::Answer("Looking at the files first.".into()),
        call("c1", "bash", &label),
        result("c1", "bash", &label, done("a.rs")),
        more("Done."),
        Event::Writing(Writing::Over),
        Event::Answer("Done.".into()),
        task_ended("done", 1000),
    ];
    let screen = shown(&streamed);
    assert_eq!(
        screen.matches("Looking at the files first.").count(),
        1,
        "{screen}"
    );
    let said = screen.find("Looking").unwrap();
    assert!(said < screen.find("Ran ls").unwrap(), "{screen}");
    assert!(
        screen.find("Ran ls").unwrap() < screen.find("Done.").unwrap(),
        "{screen}"
    );
}

#[test]
fn a_task_stopped_while_it_writes_keeps_what_was_shown() {
    let streamed = [
        Event::TaskStarted("explain".into()),
        more("Hash maps hash.\n\nThe bu"),
        task_ended("interrupted", 1000),
    ];
    let screen = shown(&streamed);
    assert!(screen.contains("Hash maps hash."), "{screen}");
    assert!(screen.contains("The bu"), "{screen}");
    assert!(screen.contains("Stopped after"), "{screen}");
}

#[test]
fn a_reply_asked_again_shows_its_words_once_and_says_so_if_some_were_printed() {
    let streamed = [
        Event::TaskStarted("explain".into()),
        more("Draft"),
        Event::Writing(Writing::Again),
        more("Final words."),
        Event::Writing(Writing::Over),
        Event::Answer("Final words.".into()),
        task_ended("done", 1000),
    ];
    let screen = shown(&streamed);
    assert!(!screen.contains("Draft"), "{screen}");
    assert!(
        !screen.contains("asked again"),
        "nothing was printed: {screen}"
    );
    let printed = [
        Event::TaskStarted("explain".into()),
        more("First block.\n\nSecond"),
        Event::Writing(Writing::Again),
        more("Final words."),
        Event::Answer("Final words.".into()),
        task_ended("done", 1000),
    ];
    let screen = shown(&printed);
    assert!(screen.contains("asked again"), "{screen}");
    assert_eq!(screen.matches("Final words.").count(), 1, "{screen}");
}

#[test]
fn another_replys_words_do_not_run_into_the_last_ones() {
    let streamed = [
        Event::TaskStarted("explain".into()),
        more("Not finished."),
        Event::Writing(Writing::Over),
        more("Finished."),
        Event::Writing(Writing::Over),
        Event::Answer("Finished.".into()),
        task_ended("done", 1000),
    ];
    let screen = shown(&streamed);
    assert!(!screen.contains("Not finished.Finished."), "{screen}");
    assert!(screen.contains("Not finished.\n\nFinished."), "{screen}");
}

#[test]
fn an_agents_words_are_drawn_only_in_its_own_view() {
    let mut app = app();
    let mut term = Term::new(&app);
    let now = Instant::now();
    app.event(Event::TaskStarted("work".into()), now);
    let started = Event::Started {
        id: "a1".into(),
        name: "scout".into(),
    };
    app.event(started, now);
    app.frame(in_session("a1", Event::TaskStarted("look".into())), now);
    app.frame(in_session("a1", more("The agent writes.")), now);
    let screen = term.draw(&mut app, now);
    assert!(!screen.contains("The agent writes."), "{screen}");
    app.show("a1");
    term.draw(&mut app, now + Duration::from_millis(100));
    let screen = term.draw(&mut app, now + Duration::from_millis(200));
    assert!(screen.contains("The agent writes."), "{screen}");
}

#[test]
fn a_new_width_mid_answer_ends_as_the_answer_drawn_at_it() {
    let draw = |streaming: bool| {
        let mut app = app();
        let mut term = Term::new(&app);
        let mut now = Instant::now();
        app.event(Event::TaskStarted("explain".into()), now);
        if streaming {
            app.event(more("Hash maps hash the key.\n\nThe hash "), now);
        }
        term.draw(&mut app, now);
        now += Duration::from_millis(100);
        term.resize(&mut app, 40, 120, now);
        term.draw(&mut app, now);
        if streaming {
            app.event(more("picks a bucket.\n\n- one\n- two"), now);
            now += Duration::from_millis(100);
            term.draw(&mut app, now);
        }
        app.event(Event::Answer(ANSWER.into()), now);
        app.event(task_ended("done", 1000), now);
        term.draw(&mut app, now + Duration::from_millis(100))
    };
    assert_eq!(draw(true), draw(false));
}

fn thought(text: &str) -> Event {
    Event::Writing(Writing::Thought(text.into()))
}

#[test]
fn what_the_model_thinks_shows_while_it_thinks_and_is_kept_folded_before_its_answer() {
    let mut app = app();
    let mut term = Term::new(&app);
    let mut now = Instant::now();
    let mut step = |app: &mut App, term: &mut Term, event: Option<Event>| {
        if let Some(event) = event {
            app.event(event, now);
        }
        for _ in 0..6 {
            now += Duration::from_millis(100);
            term.draw(app, now);
        }
        term.draw(app, now)
    };
    step(
        &mut app,
        &mut term,
        Some(Event::TaskStarted("plan it".into())),
    );
    let screen = step(
        &mut app,
        &mut term,
        Some(thought(
            "**Weighing the options**\n\nA map keeps it simple.",
        )),
    );
    assert!(screen.contains("Thinking"), "{screen}");
    assert!(screen.contains("A map keeps it simple."), "{screen}");
    assert!(screen.contains("ctrl+o to open"), "{screen}");
    step(&mut app, &mut term, Some(more("Use a map.")));
    step(&mut app, &mut term, Some(Event::Writing(Writing::Over)));
    step(
        &mut app,
        &mut term,
        Some(Event::Answer("Use a map.".into())),
    );
    let screen = step(&mut app, &mut term, Some(task_ended("done", 1000)));
    let kept = screen.find("Thought for").expect(&screen);
    assert!(
        screen
            .get(kept..)
            .unwrap()
            .starts_with("Thought for Ns · Weighing the options"),
        "{screen}"
    );
    assert!(kept < screen.find("Use a map.").unwrap(), "{screen}");
    assert!(
        !screen.contains("A map keeps it simple."),
        "folded: {screen}"
    );
    app.input(ctrl('o'), Instant::now());
    let screen = step(&mut app, &mut term, None);
    assert!(screen.contains("A map keeps it simple."), "open: {screen}");
    assert_eq!(screen.matches("Use a map.").count(), 1, "{screen}");
}

#[test]
fn a_reply_asked_again_forgets_what_it_thought() {
    let screen = shown(&[
        Event::TaskStarted("plan it".into()),
        thought("A first try."),
        Event::Writing(Writing::Again),
        thought("A second."),
        more("Done."),
        Event::Answer("Done.".into()),
        task_ended("done", 1000),
    ]);
    assert_eq!(screen.matches("Thought for").count(), 1, "{screen}");
}

#[test]
fn ctrl_o_opens_what_the_commands_printed_and_folds_it_again() {
    let (mut app, now) = (app(), Instant::now());
    let mut term = Term::new(&app);
    let printed: Vec<String> = (1..=40).map(|n| format!("row {n}.")).collect();
    let report = format!(
        "Exit code: 0\nWall time: 0.4 seconds\nOutput:\n{}",
        printed.join("\n")
    );
    let ran = ran("seq 40");
    app.event(Event::TaskStarted("count".into()), now);
    app.event(call("c1", "bash", &ran), now);
    app.event(result("c1", "bash", &ran, done(&report)), now);
    let screen = term.draw(&mut app, now);
    assert!(screen.contains("+35 lines (ctrl+o to open)"), "{screen}");
    assert!(!screen.contains("row 20."), "{screen}");
    app.input(ctrl('o'), now);
    let screen = term.draw(&mut app, now);
    assert!(screen.contains("row 20."), "open: {screen}");
    assert!(!screen.contains("ctrl+o to open"), "{screen}");
    assert_eq!(screen.matches("seq 40").count(), 1, "{screen}");
    app.input(ctrl('o'), now);
    let screen = term.draw(&mut app, now);
    assert!(!screen.contains("row 20."), "folded again: {screen}");
}

#[test]
fn what_a_command_printed_opens_with_its_spaces_and_columns() {
    // The bug: opened, each row was wrapped by words, so it lost its indent and its columns.
    let (mut app, now) = (app(), Instant::now());
    let mut term = Term::new(&app);
    let wide = format!("    let total = {};", "amount + ".repeat(8));
    let report = format!(
        "Exit code: 0\nWall time: 0.4 seconds\nOutput:\n\
         drwxr-xr-x   3 me  staff    96 src\n-rw-r--r--   1 me  staff  1204 a.rs\n{wide}"
    );
    let ran = ran("ls -l");
    app.event(Event::TaskStarted("look".into()), now);
    app.event(call("c1", "bash", &ran), now);
    app.event(result("c1", "bash", &ran, done(&report)), now);
    app.input(ctrl('o'), now);
    let screen = term.draw(&mut app, now);
    // A row longer than the terminal is broken where it ends.
    let rows: Vec<&str> = (screen.lines())
        .skip_while(|row| !row.starts_with("  └ "))
        .take(4)
        .collect();
    let (first, second) = wide.split_at(56);
    assert_eq!(
        rows,
        [
            "  └ drwxr-xr-x   3 me  staff    96 src",
            "    -rw-r--r--   1 me  staff  1204 a.rs",
            &format!("    {first}"),
            &format!("    {second}"),
        ],
        "{screen}"
    );
}

#[test]
fn a_request_that_waits_to_be_asked_again_says_why_and_for_how_long() {
    let mut app = app();
    let mut term = Term::new(&app);
    let now = Instant::now();
    app.event(Event::TaskStarted("explain".into()), now);
    let waits = Writing::Waits {
        why: format!("OpenRouter answered 429: slow down {}", "now ".repeat(30)),
        millis: 6_000,
    };
    app.event(Event::Writing(waits), now);
    let screen = term.draw(&mut app, now + Duration::from_millis(1_500));
    let row = screen
        .lines()
        .find(|row| row.contains("429"))
        .expect(&screen);
    assert!(row.trim_end().ends_with("· asked again in Ns"), "{screen}");
    let screen = term.draw(&mut app, now + Duration::from_millis(6_100));
    assert!(!screen.contains("429"), "it is being asked: {screen}");
}

#[test]
fn a_transcript_keeps_no_rows_it_can_draw_again() {
    let mut now = Instant::now();
    let mut app = app();
    let mut term = Term::new(&app);
    let controls = "Pick one.\n\n<Button onpress={{send(`go`)}}>Go</Button>\n";
    for event in [
        Event::TaskStarted("explain".into()),
        result("c1", "bash", &ran("ls"), done("Exit code: 0")),
        Event::Answer("Said whole.".into()),
        // Printed in part as it grows.
        more("The first block.\n\nThe second."),
        Event::Answer("The first block.\n\nThe second.".into()),
        Event::Answer(controls.into()),
        // It waits for the answer worked, which the next task leaves as it is.
        Event::Note("meanwhile".into()),
        Event::TaskStarted("go on".into()),
    ] {
        app.event(event, now);
        now += Duration::from_millis(100);
        term.draw(&mut app, now);
    }
    // Rows that read the same at any width have nothing else to be drawn from.
    app.push(0, vec![Line::from("Rows as they are.")]);
    let printed = term.draw(&mut app, now);
    let blocks = &app.shown().blocks;
    assert_eq!(blocks.len(), 8);
    for block in blocks {
        let kept = !block.lines.is_empty();
        assert_eq!(kept, block.draw.is_none(), "{:?}", block.at(60).lines);
    }
    // The transcript printed again from what is kept reads as it was printed.
    app.redraw();
    let again = term.draw(&mut app, now);
    for said in [
        "Said whole.",
        "The second.",
        "Go",
        "meanwhile",
        "as they are",
    ] {
        assert!(printed.contains(said), "{said}: {printed}");
    }
    assert_eq!(again, printed);
}

#[test]
fn a_reply_asked_again_is_shown_at_a_pace_as_the_first_was() {
    // The bug: after a host's failure the second try's words jumped in as the network handed them.
    let words: Vec<String> = (1..=40).map(|n| format!("word{n}")).collect();
    let words = words.join(" ");
    let first_frame = |events: &[Event]| {
        let mut app = app();
        let mut term = Term::new(&app);
        let mut now = Instant::now();
        for event in events {
            now += Duration::from_millis(500);
            app.event(event.clone(), now);
            term.draw(&mut app, now);
        }
        term.contents()
    };
    let task = Event::TaskStarted("explain".into());
    let first = first_frame(&[task.clone(), more(&words)]);
    assert!(
        first.contains("word1 ") && !first.contains("word40"),
        "{first}"
    );
    let again = Event::Writing(Writing::Again);
    let second = first_frame(&[task, more("Draft"), again, more(&words)]);
    assert_eq!(second, first);
}
