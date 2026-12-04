use ratatui::text::Line;

use super::*;
use crate::wrap::line_width;

fn texts(rows: &[Line<'static>]) -> Vec<String> {
    rows.iter().map(ToString::to_string).collect()
}

#[test]
fn a_frame_is_as_wide_as_asked_whatever_its_rows_hold() {
    let rows = vec![
        Line::from("short"),
        Line::from("a row far longer than the frame it is put in"),
        Line::from("\u{3b1}\u{3b2} \u{1f600} wide"),
    ];
    let framed = framed(rows, 20, Style::new(), false);
    assert_eq!(framed.len(), 5);
    for row in &framed {
        assert_eq!(line_width(row), 20, "{:?}", texts(&framed));
    }
    assert!(texts(&framed)[0].starts_with('\u{256d}'));
}

#[test]
fn cells_side_by_side_fill_the_shorter_one_and_keep_no_trailing_space() {
    let left = vec![Line::from("one"), Line::from("two")];
    let right = vec![Line::from("three")];
    let rows = besides(&[left, right], &[6, 6], 2);
    assert_eq!(texts(&rows), vec!["one     three", "two"]);
}

#[test]
fn columns_too_narrow_are_none_and_wide_enough_ones_share_the_width() {
    assert_eq!(columns(3, 20, 3, 12), None);
    assert_eq!(columns(2, 30, 2, 12), Some(vec![14, 14]));
    assert_eq!(columns(0, 30, 2, 1), None);
}

#[test]
fn a_centred_line_has_as_much_air_on_each_side_as_it_can() {
    let row = centred(Line::from("ab"), 8);
    assert_eq!(row.to_string(), "   ab   ");
}
