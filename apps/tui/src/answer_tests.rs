use std::time::{Duration, Instant};

use ratatui::text::Line;

use super::*;

/// The live area of a tall window: every test answer fits in it, but where one says it does not.
const ROOM: usize = 400;

/// An answer of every kind of block a model writes, a blank line between each.
const KINDS: &str = "## How a hash map works

A hash map keeps **pairs** of a key and a value, and finds a value by its key in `O(1)`.

1. The key is hashed.

2. The hash picks a bucket.
   - a nested point
   - another one

3. The bucket holds the pair.

```rust title=\"src/map.rs\"
let mut map = HashMap::new();
map.insert(\"a\", 1);
```

| Operation | Average | Worst |
|---|---|---|
| insert | O(1) | O(n) |
| lookup | O(1) | O(n) |

> [!TIP] Capacity
> Reserve room up front when the size is known.

> [!STEPS]
1. **Hash**
   Compute the key's hash.
2. **Probe**
   Find the slot.

> [!PROS]
- fast lookups

> [!CONS]
- no order

> [!STATS]
- **3×** faster
- **−40%** memory

> Premature optimization is the root of all evil.
> — Donald Knuth

The end, with a note.[^1]

[^1]: Knuth, 1974.
";

/// The rest of the forms: tabs holding sides, a fold, a tree, a diff, a formula, sources.
const FORMS: &str = "Pick by the load.

> [!TABS]
#### PostgreSQL
> [!PROS]
- concurrent writes

> [!CONS]
- needs a server

#### SQLite
> [!PROS]
- one file

---
Pick PostgreSQL when many write at once.

> [!DETAILS] Full log
> line one
> line two

```tree
src/
├── map.rs   the map
└── lib.rs
```

```diff
- old line
+ new line
```

$$ e^{i\\pi} + 1 = 0 $$

- [x] measured
- [ ] tuned

> [!SOURCES]
- [The Rust book](https://doc.rust-lang.org/book/)
";

/// Each step of `text` arrives in pieces of `step` characters, a frame drawn after each; the
/// rows the terminal prints, as the screen joins its blocks (a blank row after each), then the
/// rows the live area shows at each frame.
fn streamed(
    text: &str,
    step: usize,
    width: usize,
) -> (Vec<Line<'static>>, Vec<Vec<Line<'static>>>) {
    streamed_in(text, step, width, ROOM)
}

/// As `streamed`, with a live area of `room` rows.
fn streamed_in(
    text: &str,
    step: usize,
    width: usize,
    room: usize,
) -> (Vec<Line<'static>>, Vec<Vec<Line<'static>>>) {
    streamed_as(Answer::default(), text, step, width, room)
}

/// As `streamed_in`, from `answer`.
fn streamed_as(
    mut answer: Answer,
    text: &str,
    step: usize,
    width: usize,
    room: usize,
) -> (Vec<Line<'static>>, Vec<Vec<Line<'static>>>) {
    let mut printed = vec![];
    let mut lives = vec![];
    let start = Instant::now();
    let mut now = start;
    let chars: Vec<char> = text.chars().collect();
    for piece in chars.chunks(step) {
        answer.more(&piece.iter().collect::<String>());
        now += Duration::from_millis(100);
        if let Some(block) = answer.frame(width, room, now, Some(start)) {
            printed.extend(block.lines);
            if !block.goes_on {
                printed.push(Line::default());
            }
        }
        lives.push(answer.live().to_vec());
    }
    let (_, rest) = answer.end(text.to_string(), width);
    if let Some(rest) = rest {
        printed.extend(rest.lines);
        printed.push(Line::default());
    }
    (printed, lives)
}

/// The rows an answer said whole prints.
fn whole(text: &str, width: usize) -> Vec<Line<'static>> {
    let mut rows = crate::cells::agent(text, width);
    rows.push(Line::default());
    rows
}

#[test]
fn an_answer_printed_as_it_grows_ends_as_the_whole_answer_draws() {
    for width in [40, 80, 120] {
        for step in [1, 3, 7, 50, 400] {
            for text in [KINDS, FORMS] {
                let (printed, _) = streamed(text, step, width);
                assert_eq!(
                    printed,
                    whole(text, width),
                    "width {width}, pieces of {step}"
                );
            }
        }
    }
}

/// What a thought shows while it is written (`thought.rs`), cut wherever the text may end.
#[test]
fn the_latest_rows_of_a_text_are_the_last_the_whole_of_it_draws() {
    for text in [KINDS, FORMS, CARD] {
        for (end, _) in text.char_indices() {
            let written = text.split_at(end).0.trim();
            let whole = crate::cells::agent(written, 40);
            for least in [1, 6] {
                let latest = markdown::latest(written, 40, least);
                assert!(whole.ends_with(&latest), "{written}");
                let worded = latest.iter().filter(|row| !crate::wrap::is_blank(row));
                let enough = worded.count() >= least;
                assert!(enough || latest.len() == whole.len(), "{written}");
            }
        }
    }
}

#[test]
fn every_block_but_the_last_is_printed_while_it_grows() {
    let text = "First paragraph.\n\nSecond paragraph.\n\nThird, still growing";
    let mut answer = Answer::default();
    answer.more(text);
    let printed = answer.frame(80, ROOM, Instant::now(), None).unwrap();
    let rows: Vec<String> = printed.lines.iter().map(ToString::to_string).collect();
    assert_eq!(rows, ["First paragraph.", "", "Second paragraph."]);
    let live: Vec<String> = answer.live().iter().map(ToString::to_string).collect();
    assert_eq!(live, ["Third, still growing"]);
}

#[test]
fn it_is_drawn_again_once_a_frame_at_most() {
    let mut answer = Answer::default();
    let now = Instant::now();
    answer.more("One.\n\nTwo");
    answer.frame(80, ROOM, now, Some(now));
    answer.more(".\n\nThree");
    assert!(
        answer
            .frame(80, ROOM, now + Duration::from_millis(10), Some(now))
            .is_none()
    );
    assert_eq!(answer.live()[0].to_string(), "Two");
    let printed = answer.frame(80, ROOM, now + FRAME, Some(now)).unwrap();
    assert_eq!(printed.lines[0].to_string(), "Two.");
}

#[test]
fn a_new_width_prints_it_again_from_the_top_at_that_width() {
    let text = "A first paragraph long enough to wrap at a narrow width.\n\nThe second.\n\nThird";
    let mut answer = Answer::default();
    answer.more(text);
    answer.frame(80, ROOM, Instant::now(), None);
    answer.replayed();
    let again = answer.frame(20, ROOM, Instant::now(), None).unwrap();
    let markdown::Drawn {
        mut rows, starts, ..
    } = markdown::drawn(text, 20, &mut Widgets::default());
    rows.truncate(starts[2].row - 1);
    assert_eq!(again.lines, rows);
    let (_, rest) = answer.end(format!("{text} ends."), 20);
    let all = crate::cells::agent(&format!("{text} ends."), 20);
    assert_eq!(rest.unwrap().lines, all[starts[2].row..]);
}

#[test]
fn an_unfinished_fence_table_or_bold_never_shows_its_markup() {
    let lives = [KINDS, FORMS].map(|text| streamed(text, 1, 80).1);
    for live in lives.into_iter().flatten() {
        let rows: Vec<String> = live.iter().map(ToString::to_string).collect();
        for row in &rows {
            for markup in ["```", "**", "> [!", "|---"] {
                assert!(!row.contains(markup), "{markup} in {row:?} of {rows:#?}");
            }
        }
    }
}

#[test]
fn words_asked_again_start_over_and_say_whether_any_were_printed() {
    let mut answer = Answer::default();
    answer.more("Half");
    answer.frame(80, ROOM, Instant::now(), None);
    assert!(!answer.again(), "nothing printed: the live rows go");
    assert!(answer.live().is_empty());
    answer.more("One.\n\nTwo");
    answer.frame(80, ROOM, Instant::now(), None);
    assert!(answer.again(), "a block printed stays in the scrollback");
}

#[test]
fn words_that_come_after_a_frames_first_look_wait_for_the_next_frame() {
    // The frame's first look is the update that turns the spinner: the words are drawn with it,
    // never in an update of their own.
    let (mut answer, now) = (Answer::default(), Instant::now());
    answer.more("One");
    answer.frame(80, ROOM, now, Some(now));
    answer.frame(80, ROOM, now + FRAME, Some(now));
    answer.more(" two");
    answer.frame(80, ROOM, now + FRAME + Duration::from_millis(30), Some(now));
    assert_eq!(answer.live()[0].to_string(), "One");
    answer.frame(80, ROOM, now + FRAME * 2, Some(now));
    assert_eq!(answer.live()[0].to_string(), "One two");
}

/// A block taller than the live area: a long program, a long list, a long quote.
fn tall() -> Vec<String> {
    let code = (1..=40)
        .map(|n| format!("let x{n} = {n};\n"))
        .collect::<Vec<_>>()
        .concat();
    let list = (1..=30).map(|n| format!("- item {n}, said in a few words\n"));
    let list = list.collect::<Vec<_>>().concat();
    let quote = (1..=30).map(|n| format!("> line {n} of a quote\n>\n"));
    let quote = quote.collect::<Vec<_>>().concat();
    let numbered = (1..=14)
        .map(|n| format!("{n}. step {n}\n"))
        .collect::<Vec<_>>()
        .concat();
    vec![
        format!("Before.\n\n```rust\n{code}```\n\nAfter."),
        format!("A list:\n\n{list}\nAfter."),
        format!("{quote}\nAfter."),
        format!("```rust\n{code}```"),
        format!("Steps:\n\n{numbered}\nAfter."),
    ]
}

#[test]
fn a_block_taller_than_the_live_area_is_printed_as_its_parts_settle() {
    let room = 8;
    for text in tall() {
        for step in [1, 5, 40] {
            let (printed, lives) = streamed_in(&text, step, 80, room);
            assert_eq!(printed, whole(&text, 80), "pieces of {step}: {text}");
            let most = lives.iter().map(Vec::len).max().unwrap_or(0);
            assert!(most <= room, "{most} live rows, pieces of {step}: {text}");
        }
    }
}

#[test]
fn a_link_named_before_its_label_is_defined_prints_as_a_link() {
    let text = "See [the guide][g] and [docs] for more.\n\nA second paragraph.\n\n\
                [g]: https://a.example/guide\n[docs]: https://a.example/docs\n";
    for step in [1, 4, 30] {
        let (printed, _) = streamed(text, step, 80);
        assert_eq!(printed, whole(text, 80), "pieces of {step}");
    }
}

#[test]
fn a_link_never_defined_is_held_no_longer_than_the_live_area_holds() {
    let lines = (1..=20)
        .map(|n| format!("Paragraph {n}.\n\n"))
        .collect::<Vec<_>>()
        .concat();
    let text = format!("See [the guide][g].\n\n{lines}The end.");
    let (printed, lives) = streamed_in(&text, 6, 80, 8);
    assert_eq!(printed, whole(&text, 80));
    assert!(lives.iter().all(|live| live.len() <= 8));
}

#[test]
fn a_tight_list_made_loose_after_it_filled_the_live_area_loses_no_words() {
    // Its first items were printed tight, before a blank line made the list loose: they stay so,
    // the rest drawn loose. Every item is printed once, in its order.
    let items = (1..=14)
        .map(|n| format!("- item {n}\n"))
        .collect::<Vec<_>>()
        .concat();
    let text = format!("{items}\n- the last, after a blank\n\nAfter.");
    let (printed, _) = streamed_in(&text, 3, 80, 8);
    let words: Vec<String> = (printed.iter().map(ToString::to_string))
        .filter(|row| !row.is_empty())
        .collect();
    let all: Vec<String> = (whole(&text, 80).iter().map(ToString::to_string))
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(words, all);
}

/// An answer with a card whose chart's data is written slowly.
const CARD: &str = "The plan.\n\n<state pods={12} />\n\n<card>\n<metric label=\"Pods\" value={pods} />\n\
<chart type=\"bar\" data={[{label: \"a\", value: 3}, {label: \"b\", value: 5}, {label: \"c\", value: 2}]} />\n\
<slider bind=\"pods\" min=1 max=40 label=\"Pods\" />\n</card>\n\nDone.";

#[test]
fn shown_at_a_pace_with_its_stand_ins_it_still_ends_as_the_whole_answer_draws() {
    let mut texts = vec![KINDS.to_owned(), FORMS.to_owned(), CARD.to_owned()];
    texts.extend(tall());
    for text in &texts {
        for step in [2, 9, 60] {
            let (printed, _) = streamed_as(Answer::paced(), text, step, 80, 12);
            assert_eq!(printed, whole(text, 80), "pieces of {step}: {text}");
        }
    }
}

#[test]
fn a_line_held_back_a_while_shows_a_stand_in_where_it_will_be_and_a_card_no_empty_frame() {
    let mut answer = Answer::paced();
    let start = Instant::now();
    let mut now = start;
    let mut frame = |answer: &mut Answer, text: &str, wait: u64| {
        answer.more(text);
        for _ in 0..wait {
            now += FRAME;
            answer.frame(60, 40, now, Some(start));
        }
        answer
            .live_at(now, Motion::Off)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let rows = frame(&mut answer, "Plan.\n\n<card>\n", 8);
    assert!(
        rows.iter().any(|row| row.starts_with("│ ━")),
        "a stand-in in the card: {rows:?}"
    );
    let rows = frame(
        &mut answer,
        "<metric label=\"Pods\" value={4} />\n<chart data={[1, ",
        1,
    );
    assert!(
        !rows.iter().any(|row| row.contains('▃')),
        "too soon for one: {rows:?}"
    );
    let rows = frame(&mut answer, "2, 3", 6);
    assert!(
        rows.iter().any(|row| row.starts_with("│ ▃▅▂")),
        "the chart's: {rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains("Pods")), "{rows:?}");
}

#[test]
fn a_row_new_in_view_comes_up_from_dim() {
    use ratatui::style::Modifier;
    let mut answer = Answer::paced();
    let start = Instant::now();
    answer.more("One word");
    answer.frame(60, 40, start, Some(start));
    let dim = |rows: Vec<Line<'static>>| {
        rows[0]
            .spans
            .iter()
            .all(|span| span.style.add_modifier.contains(Modifier::DIM))
    };
    assert!(dim(answer.live_at(start, Motion::On)));
    assert!(!dim(answer.live_at(start + crate::motion::FADE, Motion::On)));
    assert!(!dim(answer.live_at(start, Motion::Off)));
}
