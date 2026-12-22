use crossterm::event::KeyEventKind;

use super::*;

/// `text` as the console hands a paste over: each key pressed, then let go.
fn keys(text: &str) -> Vec<Event> {
    let key = |c: char| match c {
        '\n' => KeyCode::Enter,
        '\t' => KeyCode::Tab,
        c => KeyCode::Char(c),
    };
    (text.chars().map(key))
        .flat_map(|code| {
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            let up = KeyEvent::new_with_kind(code, key.modifiers, KeyEventKind::Release);
            [Event::Key(key), Event::Key(up)]
        })
        .collect()
}

#[test]
fn lines_that_came_at_once_are_one_paste() {
    let inputs = inputs(keys("fn a() {\n\tb();\n}\n"));
    let [Input::Paste(text)] = inputs.as_slice() else {
        panic!("{} inputs", inputs.len());
    };
    assert_eq!(text, "fn a() {\n\tb();\n}\n");
}

#[test]
fn what_a_person_types_stays_keys() {
    for typed in ["y\n", "\n", "a long line with no end"] {
        let pressed = inputs(keys(typed));
        assert_eq!(pressed.len(), typed.chars().count(), "{typed:?}");
        assert!(pressed.iter().all(|input| matches!(input, Input::Key(_))));
    }
}

#[test]
fn a_command_key_is_never_part_of_a_paste() {
    let mut events = keys("abcd\n");
    let stop = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    events.push(Event::Key(stop));
    let inputs = inputs(events);
    assert!(matches!(&inputs[..], [Input::Paste(_), Input::Key(key)] if *key == stop));
}

#[test]
fn a_character_of_altgr_is_typed_plain() {
    let at = KeyEvent::new(
        KeyCode::Char('@'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    let inputs = inputs(vec![Event::Key(at)]);
    let plain = KeyEvent::new(KeyCode::Char('@'), KeyModifiers::NONE);
    assert!(matches!(&inputs[..], [Input::Key(key)] if *key == plain));
}
