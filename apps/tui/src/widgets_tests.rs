use flowdown_widgets::Effect;

use super::*;
use crate::markdown;

/// The answer drawn at `width` with `w`'s state, as the rows read.
fn drawn(text: &str, width: usize, w: &mut Widgets) -> Vec<String> {
    let drawn = markdown::drawn(text, width, w);
    drawn.rows.iter().map(ToString::to_string).collect()
}

fn has(rows: &[String], words: &str) -> bool {
    rows.iter().any(|row| row.contains(words))
}

const SLIDER: &str = "<state pods={12} />\n\n<card>\n<slider bind=\"pods\" min=1 max=40 label=\"Pods\" />\n\nCost: {(pods * 1.4).toFixed(1)} a month\n</card>\n";

#[test]
fn a_slider_moved_with_the_arrows_changes_what_the_card_says() {
    let mut w = Widgets::default();
    let rows = drawn(SLIDER, 40, &mut w);
    assert!(has(&rows, "Cost: 16.8 a month"), "{rows:#?}");
    assert!(w.has_controls() && !w.focused());
    assert!(w.enter());
    assert!(w.key(Key::Right));
    let rows = drawn(SLIDER, 40, &mut w);
    assert!(has(&rows, "Cost: 18.2 a month"), "{rows:#?}");
    assert!(w.key(Key::End));
    let rows = drawn(SLIDER, 40, &mut w);
    assert!(has(&rows, "Cost: 56.0 a month"), "{rows:#?}");
    assert!(!w.key(Key::Right), "past its end it does not move");
}

#[test]
fn a_slider_whose_min_is_above_its_max_stays_where_it_is() {
    // `max` is 100 when none is given, or when the one given comes to nothing.
    let mut w = Widgets::default();
    let text = "<slider bind=\"x\" min=200 label=\"X\" />\n";
    let before = drawn(text, 40, &mut w);
    assert!(has(&before, "200"), "{before:#?}");
    assert!(w.enter());
    for key in [Key::Right, Key::Left, Key::Home, Key::End] {
        assert!(!w.key(key), "there is nowhere to go");
    }
    assert!(has(&drawn(text, 40, &mut w), "200"));
}

/// A card as a model wrote it: a `let` as an assignment, with a `>` in its expression.
const ASSIGNED: &str = "<state income={4000} spent={3000} />\n\n<card>\n<let saved = income - spent />\n\
<let rate = income > 0 ? saved / income * 100 : 0 />\n<metric label=\"Saved\" value={saved} />\n\
<slider bind=\"spent\" min=0 max=4000 label=\"Spent\" />\n\nRate: {rate}%\n\n\
<button send=\"plan\">Send it</button>\n</card>\n";

#[test]
fn a_let_written_as_an_assignment_keeps_the_rest_of_the_card() {
    let mut w = Widgets::default();
    let rows = drawn(ASSIGNED, 60, &mut w);
    assert!(has(&rows, "Rate: 25%"), "{rows:#?}");
    assert!(has(&rows, "1000") && has(&rows, "Send it"), "{rows:#?}");
    assert!(w.has_controls());
}

#[test]
fn every_row_of_a_card_stays_within_the_width() {
    let mut w = Widgets::default();
    for width in [12, 30, 80] {
        for row in drawn(SLIDER, width, &mut w) {
            assert!(crate::wrap::width(&row) <= width, "{row:?} at {width}");
        }
    }
}

#[test]
fn a_button_pressed_hands_what_it_sends_to_the_app_once() {
    let text = "<state n={3} />\n\n<button onpress={send(`Deploy ${n} pods`)}>Go</button>\n";
    let mut w = Widgets::default();
    let rows = drawn(text, 40, &mut w);
    assert!(has(&rows, "[ Go ]"), "{rows:#?}");
    w.enter();
    assert!(!w.key(Key::Text('x')), "a button takes no typing");
    assert!(w.key(Key::Enter));
    let sent: Vec<String> = w
        .effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Send { text, .. } => Some(text),
            Effect::App { .. } => None,
        })
        .collect();
    assert_eq!(sent, ["Deploy 3 pods"]);
    assert!(w.effects().is_empty(), "taken once");
}

#[test]
fn boxes_of_a_loop_tick_into_one_list_and_the_count_follows() {
    let text = "<state done={[]} />\n\n{#each ['lint', 'test', 'ship'] as step}\n<checkbox bind=\"done\" value={step}>{step}</checkbox>\n{/each}\n\n<caption>{done.length} of 3 done</caption>\n";
    let mut w = Widgets::default();
    let rows = drawn(text, 40, &mut w);
    assert!(
        has(&rows, "[ ] lint") && has(&rows, "0 of 3 done"),
        "{rows:#?}"
    );
    w.enter();
    assert!(w.key(Key::Space));
    drawn(text, 40, &mut w);
    assert!(w.walk(true) && w.walk(true));
    assert!(w.key(Key::Enter));
    let rows = drawn(text, 40, &mut w);
    assert!(has(&rows, "[✓] lint") && has(&rows, "[ ] test") && has(&rows, "[✓] ship"));
    assert!(has(&rows, "2 of 3 done"), "{rows:#?}");
    assert!(!w.walk(true), "Tab past the last box leaves the answer");
    assert!(!w.focused());
}

#[test]
fn a_form_takes_what_is_typed_and_is_sent_once() {
    let text = "<form onsubmit={send(`Hi ${name}`)}>\n<input bind=\"name\" placeholder=\"Your name\" />\n<button submit>Send</button>\n</form>\n";
    let mut w = Widgets::default();
    let rows = drawn(text, 40, &mut w);
    assert!(has(&rows, "Your name"), "{rows:#?}");
    w.enter();
    for c in "Ann".chars() {
        assert!(w.key(Key::Text(c)));
        drawn(text, 40, &mut w);
    }
    let rows = drawn(text, 40, &mut w);
    assert!(has(&rows, "› Ann"), "{rows:#?}");
    assert!(w.walk(true));
    assert!(w.key(Key::Enter));
    let first = w.effects();
    assert!(matches!(first.as_slice(), [Effect::Send { text, .. }] if text == "Hi Ann"));
    drawn(text, 40, &mut w);
    assert!(!w.has_controls(), "a form sent takes no keys");
}

#[test]
fn a_switch_and_a_radio_group_set_what_they_are_bound_to() {
    let text = "<state dark={false} size=\"m\" />\n\n<switch bind=\"dark\" label=\"Dark\" />\n\n<radio-group bind=\"size\">\n<radio value=\"s\">Small</radio>\n<radio value=\"m\">Medium</radio>\n</radio-group>\n\n<caption>{dark ? 'dark' : 'light'} {size}</caption>\n";
    let mut w = Widgets::default();
    let rows = drawn(text, 40, &mut w);
    assert!(has(&rows, "[ ] Dark") && has(&rows, "(•) Medium") && has(&rows, "light m"));
    w.enter();
    assert!(w.key(Key::Space));
    drawn(text, 40, &mut w);
    assert!(w.walk(true));
    assert!(w.key(Key::Enter));
    let rows = drawn(text, 40, &mut w);
    assert!(
        has(&rows, "[✓] Dark") && has(&rows, "(•) Small") && has(&rows, "dark s"),
        "{rows:#?}"
    );
}

#[test]
fn no_component_brings_an_escape_to_the_terminal() {
    // One written as it is in an attribute, and one a value holds, written by its name.
    let answer = r#"<state said={"\u001b]0;theirs\u0007"} list={["\u001b[2Jitem"]} />

<metric label="a!b" value={said} />

<card>
<title>{said}</title>
<slider bind="x" min=1 max=40 label={said} />
<input bind="y" label={said} placeholder={said} />
<button send="plan">{said}</button>
{#each list as item}
<checkbox bind="z" value={item}>{item}</checkbox>
{/each}
</card>
"#;
    let mut w = Widgets::default();
    let shown = drawn(&answer.replace('!', "\u{1b}[2J"), 60, &mut w).join("\n");
    assert!(
        shown.contains("theirs") && shown.contains("item"),
        "{shown}"
    );
    assert!(!shown.contains(['\u{1b}', '\u{7}']), "{shown:?}");
}

#[test]
fn rows_set_to_the_end_or_the_middle_have_their_air_before_them_and_empty_ones_none() {
    let text = "<title align=\"end\">\n\nDue\n\nnow\n\n</title>\n\n<caption align=\"center\">soon</caption>\n\n<metric align=\"end\" label=\"Sum\" value=5 />\n";
    let rows = drawn(text, 12, &mut Widgets::default());
    assert_eq!(
        rows,
        [
            "         Due",
            "",
            "         now",
            "",
            "    soon",
            "",
            "         Sum",
            "           5"
        ]
    );
}

#[test]
fn a_bar_of_progress_is_as_long_as_its_share_and_says_both_numbers() {
    let text = "<progress label=\"Files\" value=3 max=12 />\n\n<progress value=\"none\" />\n";
    let rows = drawn(text, 16, &mut Widgets::default());
    assert_eq!(
        rows,
        [
            "Files     3 / 12",
            "━━━━────────────",
            "",
            "────────────────"
        ]
    );
}

#[test]
fn a_grid_and_a_row_share_the_width_and_go_one_under_another_where_it_is_too_narrow() {
    let grid = "<grid columns=3>\n<metric label=\"A\" value=1 />\n<metric label=\"B\" value=2 />\n<metric label=\"C\" value=3 />\n<metric label=\"D\" value=4 />\n</grid>\n";
    let row = "<row>\n<metric label=\"A\" value=1 />\n<metric label=\"B\" value=2 />\n</row>\n";
    let at = |text: &str, width| drawn(text, width, &mut Widgets::default());
    assert_eq!(
        at(grid, 25),
        ["A        B        C", "1        2        3", "", "D", "4"]
    );
    assert_eq!(
        at(grid, 12),
        ["A", "1", "", "B", "2", "", "C", "3", "", "D", "4"]
    );
    assert_eq!(at(row, 27), ["A              B", "1              2"]);
    assert_eq!(at(row, 26), ["A", "1", "", "B", "2"]);
}

#[test]
fn a_part_keeps_to_what_it_belongs_to_and_the_rest_have_air_between() {
    let text = "<title>Trip</title>\n\n<input bind=\"a\" label=\"City\" />\n\n<button send=\"go\">Go</button>\n\n<metric label=\"Sum\" value=5 />\n\n<caption>in all</caption>\n\n<checkbox bind=\"b\">One</checkbox>\n\n<switch bind=\"c\" label=\"Two\" />\n\n{#if true}\n<radio value=\"x\">Three</radio>\n{/if}\n\n<progress value=1 max=2 />\n";
    let rows = drawn(
        &format!("<card>\n{text}</card>\n"),
        24,
        &mut Widgets::default(),
    );
    assert_eq!(
        rows,
        [
            "╭──────────────────────╮",
            "│ Trip                 │",
            "│ City                 │",
            "│ ›                    │",
            "│                      │",
            "│ [ Go ]               │",
            "│                      │",
            "│ Sum                  │",
            "│ 5                    │",
            "│ in all               │",
            "│ [ ] One              │",
            "│ [ ] Two              │",
            "│ ( ) Three            │",
            "│ ━━━━━━━━━━────────── │",
            "╰──────────────────────╯"
        ]
    );
}

#[test]
fn each_form_is_sent_by_its_own_submit() {
    let form = |name: &str| {
        format!("<form onsubmit={{send(`{name}`)}}>\n<button submit>Send</button>\n</form>\n\n")
    };
    let text = form("first") + &form("second");
    let mut w = Widgets::default();
    drawn(&text, 40, &mut w);
    w.enter();
    assert!(w.walk(true) && w.key(Key::Enter));
    drawn(&text, 40, &mut w);
    w.enter();
    assert!(w.key(Key::Enter) && !w.walk(true));
    let effects = w.effects();
    let sent = effects.iter().map(|effect| match effect {
        Effect::Send { text, .. } => text.as_str(),
        Effect::App { .. } => "",
    });
    assert_eq!(sent.collect::<Vec<_>>(), ["second", "first"]);
}

/// What stands on the plate of the button under the keyboard, when one drawn is.
fn pressed_next(text: &str, width: usize, w: &mut Widgets) -> String {
    let rows = markdown::drawn(text, width, w).rows;
    let plate = rows.iter().flat_map(|row| &row.spans).filter(|span| {
        let look = span.style.add_modifier;
        look.contains(ratatui::style::Modifier::REVERSED)
    });
    let words: String = plate.map(|span| span.content.as_ref()).collect();
    words.trim().to_owned()
}

#[test]
fn tab_walks_each_button_once_where_a_row_of_them_goes_one_under_another() {
    // The bug: the row was drawn once to be measured and again under itself, both counted, so the
    // first presses of Tab went over buttons no one saw.
    let text = "<row>\n<button send=\"one\">Deploy it now</button>\n\
        <button send=\"two\">Run the tests</button>\n\
        <button send=\"three\">Show the plan</button>\n</row>\n";
    for width in [80, 45, 24] {
        let mut w = Widgets::default();
        drawn(text, width, &mut w);
        w.enter();
        for words in ["Deploy it now", "Run the tests", "Show the plan"] {
            assert_eq!(pressed_next(text, width, &mut w), words, "at {width}");
            w.walk(true);
        }
        assert!(!w.focused(), "Tab past the last leaves the answer: {width}");
    }
}

#[test]
fn a_row_of_buttons_that_do_not_fit_their_columns_goes_one_under_another() {
    // The bug: in columns narrower than its words, a button lost their end and its `]`.
    let at = |text: &str, width| drawn(text, width, &mut Widgets::default());
    let buttons = "<button send=\"one\">Deploy it now</button>\n\
        <button send=\"two\">Run the tests</button>\n\
        <button send=\"three\">Show the plan</button>\n";
    let row = format!("<row>\n{buttons}</row>\n");
    assert_eq!(
        at(&row, 45),
        [
            "[ Deploy it now ]",
            "",
            "[ Run the tests ]",
            "",
            "[ Show the plan ]"
        ]
    );
    assert_eq!(at(&row, 55).len(), 1);
    // A grid's too, where its columns are narrower than that.
    let grid = format!("<grid columns=3>\n{buttons}</grid>\n");
    assert_eq!(at(&grid, 45).len(), 3, "{:?}", at(&grid, 45));
    assert!(at(&grid, 45)[2].contains("[               Show the plan               ]"));
    assert_eq!(at(&grid, 55).len(), 1);
    // Longer than all there is, it goes on in the next row.
    let card = "<card>\n<button send=\"one\">Deploy it now</button>\n</card>\n";
    assert_eq!(
        at(card, 18)[1..3],
        ["│ [ Deploy it no │", "│ w ]            │"]
    );
}

#[test]
fn a_form_in_a_row_too_wide_is_the_one_its_submit_sends() {
    let text = "<row justify=\"between\">\n<form onsubmit={send(`first`)}>\n\
        <input bind=\"name\" placeholder=\"Your whole name\" />\n<button submit>Send</button>\n\
        </form>\n<button send=\"other\">Do another thing</button>\n</row>\n";
    let mut w = Widgets::default();
    drawn(text, 30, &mut w);
    w.enter();
    assert!(w.walk(true) && w.key(Key::Enter));
    assert!(matches!(w.effects().as_slice(), [Effect::Send { text, .. }] if text == "first"));
    // Wider, the row fits and is drawn once: the form sent is the same one, and takes no keys.
    drawn(text, 90, &mut w);
    w.enter();
    assert_eq!(pressed_next(text, 90, &mut w), "Do another thing");
}

/// The rows of `text` at `width`, the cursor of the field under the keyboard drawn as `_`.
fn with_cursor(text: &str, width: usize, w: &mut Widgets) -> Vec<String> {
    let rows = markdown::drawn(text, width, w).rows;
    let shown = |span: &ratatui::text::Span<'_>| {
        let look = span.style.add_modifier;
        match look.contains(ratatui::style::Modifier::REVERSED) {
            true => "_".to_owned(),
            false => span.content.to_string(),
        }
    };
    rows.iter()
        .map(|row| row.spans.iter().map(shown).collect())
        .collect()
}

#[test]
fn a_fields_cursor_stands_where_the_next_letter_goes() {
    let field = "<state said=\"\" />\n\n<textarea bind=\"said\" rows=3 />\n";
    let typed = |words: &str| {
        let mut w = Widgets::default();
        drawn(field, 14, &mut w);
        w.enter();
        for c in words.chars() {
            let key = match c {
                ' ' => Key::Space,
                '\n' => Key::Enter,
                c => Key::Text(c),
            };
            assert!(w.key(key));
            drawn(field, 14, &mut w);
        }
        with_cursor(field, 14, &mut w)
    };
    assert_eq!(typed("one"), ["› one_", "  ", "  "]);
    // Past the width it goes on under itself, and the cursor with it.
    assert_eq!(typed("one two three"), ["› one two", "  three_", "  "]);
    // A space typed moves it, and a line's end.
    assert_eq!(typed("one "), ["› one _", "  ", "  "]);
    assert_eq!(typed("one two three "), ["› one two", "  three _", "  "]);
    assert_eq!(typed("one\n"), ["› one", "  _", "  "]);
    // A row filled to its end: the next letter goes under it, where the cursor waits.
    assert_eq!(typed("abcdefghijkl"), ["› abcdefghijkl", "  _", "  "]);
}

#[test]
fn a_value_is_written_in_a_cards_table_figures_and_sources_as_in_its_sentences() {
    let card = |held: &str| {
        let text = format!("<state n={{3}} place=\"bay 7\" />\n\n<card>\n\n{held}\n</card>\n");
        drawn(&text, 60, &mut Widgets::default())
    };
    let table = card("| What | Count |\n| --- | --- |\n| Pods | {n} of {n * 2} |\n");
    assert!(has(&table, "│ Pods │ 3 of 6 │"), "{table:#?}");
    let figures = card("> [!STATS]\n> - **{n}x** faster in {place}\n> - **{n * 3}** pods\n");
    assert!(has(&figures, "3x                9"), "{figures:#?}");
    assert!(has(&figures, "faster in bay 7   pods"), "{figures:#?}");
    // A figure with no number set apart is all number.
    let alone = card("> [!STATS]\n> - {n} pods\n");
    assert!(has(&alone, "3 pods"), "{alone:#?}");
    let sources = card("> [!SOURCES]\n> 1. [Report {n}](https://a.example/r) — kept in {place}\n");
    assert!(has(&sources, "Report 3 — kept in bay 7"), "{sources:#?}");
}
