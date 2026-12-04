use super::*;

#[test]
fn a_line_held_back_is_known_by_what_it_starts() {
    assert_eq!(kind("<chart data={[1, 2"), Some("chart"));
    assert_eq!(kind("  <radio-group bind=\"x\""), Some("radio-group"));
    assert_eq!(kind("| a | b"), Some("table"));
    assert_eq!(kind("$$ x^2"), Some("formula"));
    assert_eq!(kind("plain words"), None);
    assert_eq!(kind("<"), None);
}

#[test]
fn a_container_with_nothing_in_it_yet_is_known() {
    assert!(empty_container("Intro.\n\n<card>\n"));
    assert!(empty_container("<row gap=1>"));
    assert!(!empty_container(
        "<card>\n<metric label=\"a\" value={1} />\n"
    ));
    assert!(!empty_container("<metric value={1} />"));
    assert!(!empty_container("</card>"));
}

#[test]
fn the_mark_is_drawn_as_the_shape_of_what_comes_in_the_room_it_has() {
    let now = Instant::now();
    let mut rows = vec![Line::from(vec![
        Span::raw("│ "),
        Span::raw(format!("{MARK}chart")),
        Span::raw(" ".repeat(20)),
        Span::raw(" │"),
    ])];
    drawn(&mut rows, now, now, Motion::Off);
    let row = rows[0].to_string();
    assert!(row.starts_with("│ ▃▅▂▇▄▆"), "{row}");
    assert!(row.ends_with(" │"), "{row}");
    assert_eq!(width(&row), 2 + 6 + 20 + 2, "{row}");
}

#[test]
fn a_stand_in_goes_only_where_a_block_of_its_own_begins() {
    assert!(apart(""));
    assert!(apart("Intro.\n\n"));
    assert!(apart("<card>\n"));
    assert!(apart("<card>\n<metric value={1} />\n"));
    assert!(!apart("Intro, and then\n"));
}
