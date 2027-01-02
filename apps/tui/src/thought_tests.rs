use super::*;

/// The rows the live area gives it.
const ROOM: usize = 20;

fn text(rows: &[Line<'_>]) -> Vec<String> {
    rows.iter().map(ToString::to_string).collect()
}

fn thought(words: &str, now: Instant) -> Thought {
    drawn_at(words, now, 40)
}

fn drawn_at(words: &str, now: Instant, width: usize) -> Thought {
    drawn_as(words, now, width, true)
}

fn drawn_as(words: &str, now: Instant, width: usize, open: bool) -> Thought {
    let mut thought = Thought::new(now);
    thought.more(words);
    for frame in 0..40 {
        thought.frame(
            now + super::super::drawing::FRAME * frame,
            width,
            ROOM,
            open,
        );
    }
    thought
}

const WORDS: &str = "**Weighing the layout**\n\nA card holds the sliders, and the chart goes under it so the totals read first.";

#[test]
fn folded_it_shows_its_heading_and_its_latest_rows() {
    let now = Instant::now();
    let rows = drawn_as(WORDS, now, 40, false).live(
        &Open::default(),
        ROOM,
        now + Duration::from_secs(4),
        Motion::Off,
    );
    let rows = text(&rows);
    assert_eq!(rows[0], "✻ Thinking (4s · ctrl+o to open)");
    assert_eq!(rows.len(), 1 + FOLDED);
    assert!(rows.join(" ").ends_with("first."), "{rows:?}");
    assert!(rows[1..].iter().all(|row| row.starts_with("  ")));
}

#[test]
fn open_it_shows_all_of_it() {
    let now = Instant::now();
    let open = Open::default();
    open.toggle();
    let rows = text(&thought(WORDS, now).live(&open, ROOM, now, Motion::Off));
    assert_eq!(rows[0], "✻ Thinking (0s · ctrl+o to fold)");
    assert_eq!(rows[1].trim(), "Weighing the layout");
}

#[test]
fn kept_it_is_one_row_folded_and_all_of_it_open_drawn_again_as_it_is_toggled() {
    let now = Instant::now();
    let open = Open::default();
    let block = thought(WORDS, now)
        .block(now + Duration::from_secs(6), 60, open.clone())
        .unwrap();
    assert_eq!(
        text(&block.lines),
        ["✻ Thought for 6s · Weighing the layout"]
    );
    open.toggle();
    let again = text(&block.at(60).lines);
    assert_eq!(again[0], "✻ Thought for 6s");
    assert!(again.len() > 2, "{again:?}");
}

#[test]
fn a_thought_that_said_nothing_leaves_nothing() {
    let now = Instant::now();
    assert!(thought("  ", now).block(now, 60, Open::default()).is_none());
}

#[test]
fn a_long_thought_is_drawn_by_its_end_alone() {
    let long = "A paragraph of what it thinks.\n\n".repeat(2_000);
    let thought = drawn_at(&long, Instant::now(), 40);
    assert!(!thought.pace.behind(&thought.text), "all of it is shown");
    assert!(thought.words.len() < 100, "{} rows", thought.words.len());
}

#[test]
fn its_words_are_drawn_when_more_of_them_show_or_the_width_changes_and_only_then() {
    let now = Instant::now();
    let mut thought = drawn_at(WORDS, now, 40);
    let later = now + super::super::drawing::FRAME * 50;
    let first = thought.words.as_ptr();
    for _ in 0..50 {
        thought.frame(later, 40, ROOM, true);
    }
    assert_eq!(
        thought.words.as_ptr(),
        first,
        "nothing new: not drawn again"
    );
    thought.frame(later, 20, ROOM, true);
    assert!(thought.words.iter().all(|row| row.width() <= 20));
    let shown = text(&thought.words).join("");
    thought.more("\n\nAnd one thing more.");
    for frame in 51..90 {
        thought.frame(now + super::super::drawing::FRAME * frame, 20, ROOM, true);
    }
    assert_ne!(text(&thought.words).join(""), shown);
}
