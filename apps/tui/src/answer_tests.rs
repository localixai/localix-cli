use std::time::{Duration, Instant};

use ratatui::text::Line;

use super::*;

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
    let mut answer = Answer::default();
    let mut printed = vec![];
    let mut lives = vec![];
    let start = Instant::now();
    let mut now = start;
    let chars: Vec<char> = text.chars().collect();
    for piece in chars.chunks(step) {
        answer.more(&piece.iter().collect::<String>());
        now += Duration::from_millis(100);
        if let Some(block) = answer.frame(width, now, Some(start)) {
            printed.extend(block.lines);
            printed.push(Line::default());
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

#[test]
fn every_block_but_the_last_is_printed_while_it_grows() {
    let text = "First paragraph.\n\nSecond paragraph.\n\nThird, still growing";
    let mut answer = Answer::default();
    answer.more(text);
    let printed = answer.frame(80, Instant::now(), None).unwrap();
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
    answer.frame(80, now, Some(now));
    answer.more(".\n\nThree");
    assert!(
        answer
            .frame(80, now + Duration::from_millis(10), Some(now))
            .is_none()
    );
    assert_eq!(answer.live()[0].to_string(), "Two");
    let printed = answer.frame(80, now + FRAME, Some(now)).unwrap();
    assert_eq!(printed.lines[0].to_string(), "Two.");
}

#[test]
fn a_new_width_prints_it_again_from_the_top_at_that_width() {
    let text = "A first paragraph long enough to wrap at a narrow width.\n\nThe second.\n\nThird";
    let mut answer = Answer::default();
    answer.more(text);
    answer.frame(80, Instant::now(), None);
    answer.replayed();
    let again = answer.frame(20, Instant::now(), None).unwrap();
    let (mut rows, starts) = markdown::blocks(text, 20);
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
    answer.frame(80, Instant::now(), None);
    assert!(!answer.again(), "nothing printed: the live rows go");
    assert!(answer.live().is_empty());
    answer.more("One.\n\nTwo");
    answer.frame(80, Instant::now(), None);
    assert!(answer.again(), "a block printed stays in the scrollback");
}

#[test]
fn words_that_come_after_a_frames_first_look_wait_for_the_next_frame() {
    // The frame's first look is the update that turns the spinner: the words are drawn with it,
    // never in an update of their own.
    let (mut answer, now) = (Answer::default(), Instant::now());
    answer.more("One");
    answer.frame(80, now, Some(now));
    answer.frame(80, now + FRAME, Some(now));
    answer.more(" two");
    answer.frame(80, now + FRAME + Duration::from_millis(30), Some(now));
    assert_eq!(answer.live()[0].to_string(), "One");
    answer.frame(80, now + FRAME * 2, Some(now));
    assert_eq!(answer.live()[0].to_string(), "One two");
}
