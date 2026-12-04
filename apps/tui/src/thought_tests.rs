use super::*;

fn text(rows: &[Line<'_>]) -> Vec<String> {
    rows.iter().map(ToString::to_string).collect()
}

fn thought(words: &str, now: Instant) -> Thought {
    let mut thought = Thought::new(now);
    thought.more(words);
    for frame in 0..40 {
        thought.frame(now + super::super::drawing::FRAME * frame);
    }
    thought
}

const WORDS: &str = "**Weighing the layout**\n\nA card holds the sliders, and the chart goes under it so the totals read first.";

#[test]
fn folded_it_shows_its_heading_and_its_latest_rows() {
    let now = Instant::now();
    let rows = thought(WORDS, now).live(
        &Open::default(),
        40,
        20,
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
    let rows = text(&thought(WORDS, now).live(&open, 40, 20, now, Motion::Off));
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
