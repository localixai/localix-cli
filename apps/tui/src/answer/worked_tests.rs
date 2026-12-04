use super::*;

/// An answer of a card taller than the live area: twenty lines of words, a switch, twenty more,
/// a button.
fn tall() -> String {
    let words = (1..=20)
        .map(|n| format!("<caption>Line {n}</caption>\n"))
        .collect::<Vec<_>>()
        .concat();
    let more = (21..=40)
        .map(|n| format!("<caption>Line {n}</caption>\n"))
        .collect::<Vec<_>>()
        .concat();
    format!(
        "<state on={{false}} />\n\n<card>\n{words}<switch bind=\"on\" label=\"Yearly\" />\n{more}\
         <button onpress={{send(`go`)}}>Go</button>\n</card>\n"
    )
}

fn text(rows: &[Line<'_>]) -> Vec<String> {
    rows.iter().map(ToString::to_string).collect()
}

#[test]
fn a_card_taller_than_the_live_area_shows_its_top_and_says_what_is_below() {
    let mut worked = Worked::of(&tall(), 0, 50).unwrap();
    worked.frame(50);
    let rows = text(&worked.shown(12));
    assert_eq!(rows.len(), 12);
    assert_eq!(rows[0], "");
    assert!(rows[1].starts_with('╭'), "{rows:?}");
    assert!(
        rows[11].starts_with("⋯ ") && rows[11].contains("rows below"),
        "{rows:?}"
    );
}

#[test]
fn the_part_shown_follows_the_control_the_keyboard_is_on() {
    let mut worked = Worked::of(&tall(), 0, 50).unwrap();
    worked.widgets().enter(true);
    worked.frame(50);
    let rows = text(&worked.shown(12));
    assert!(rows.iter().any(|row| row.contains("Yearly")), "{rows:?}");
    assert!(rows[0].contains("rows above"), "{rows:?}");
    worked.widgets().walk(true);
    worked.frame(50);
    let rows = text(&worked.shown(12));
    assert!(rows.iter().any(|row| row.contains("Go")), "{rows:?}");
}
