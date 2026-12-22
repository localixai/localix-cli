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
