use super::*;

fn levels(spans: &[Span<'_>]) -> String {
    let mut out = String::new();
    for span in spans {
        let level = if span.style.add_modifier.contains(Modifier::BOLD) {
            'B'
        } else if span.style.add_modifier.contains(Modifier::DIM) {
            '.'
        } else {
            'o'
        };
        out.extend(span.content.chars().map(|_| level));
    }
    out
}

#[test]
fn a_light_crosses_the_word_and_starts_again() {
    let since = Instant::now();
    let at = |ms| {
        levels(&Motion::On.shimmer(
            "Working",
            Style::new(),
            since,
            since + Duration::from_millis(ms),
        ))
    };
    // Before the word: its first characters lit by the halo only.
    assert_eq!(at(0), "o......");
    // Half way: one character bold, the ones beside it plain.
    let middle = at(800);
    assert!(middle.contains("ooBoo"), "{middle}");
    assert_eq!(middle.matches('B').count(), 1, "{middle}");
    assert_eq!(at(1600), at(0), "a sweep is 1.6 s");
}

#[test]
fn still_it_is_one_plain_span_and_rows_do_not_fade() {
    let since = Instant::now();
    let spans = Motion::Off.shimmer("Working", Style::new(), since, since);
    assert_eq!(levels(&spans), "ooooooo");
    let row = Line::from("new");
    assert_eq!(Motion::Off.faded(row.clone(), Duration::ZERO), row);
}

#[test]
fn a_row_new_in_view_is_dim_for_two_frames() {
    let row = Line::from("new");
    let fresh = Motion::On.faded(row.clone(), Duration::from_millis(80));
    assert!(fresh.spans[0].style.add_modifier.contains(Modifier::DIM));
    assert_eq!(Motion::On.faded(row.clone(), FADE), row);
}
