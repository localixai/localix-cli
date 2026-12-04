use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use protocol::Event;

use super::*;
use crate::test_support::{Term, key, sent_texts};

const ANSWER: &str = "Here is a calculator.\n\n<state pods={12} />\n\n<card>\n<slider bind=\"pods\" min=1 max=40 label=\"Pods\" />\n\n<caption>Cost: {(pods * 1.4).toFixed(1)} a month</caption>\n\n<button onpress={send(`Deploy ${pods} pods`)}>Deploy</button>\n</card>\n";

fn ended() -> Event {
    Event::TaskEnded {
        status: "done".into(),
        millis: 1000,
        turns: 1,
        cost: 0.0,
    }
}

/// An app that was answered with controls, a frame drawn after each event.
fn answered() -> (App, Term, Instant) {
    let mut app = App::new(60, 60, vec![]);
    let mut term = Term::new(&app);
    let mut now = Instant::now();
    for event in [
        Event::TaskStarted("price it".into()),
        Event::Answer(ANSWER.into()),
        ended(),
    ] {
        app.event(event, now);
        now += Duration::from_millis(100);
        term.draw(&mut app, now);
    }
    (app, term, now)
}

fn press(app: &mut App, term: &mut Term, now: &mut Instant, code: KeyCode) -> String {
    app.input(key(code), *now);
    *now += Duration::from_millis(100);
    term.draw(app, *now)
}

#[test]
fn an_answer_with_controls_is_worked_from_the_keyboard_and_what_it_sends_is_said_next() {
    let (mut app, mut term, mut now) = answered();
    let screen = term.draw(&mut app, now);
    assert!(screen.contains("Cost: 16.8 a month"), "{screen}");
    assert!(screen.contains("tab to use"), "{screen}");
    // The text before the card is printed; the task's end waits under the card.
    let text = screen.find("Here is a calculator").expect(&screen);
    let card = screen.find("Pods").expect(&screen);
    assert!(text < card, "{screen}");
    let screen = press(&mut app, &mut term, &mut now, KeyCode::Tab);
    assert!(screen.contains("esc back"), "{screen}");
    press(&mut app, &mut term, &mut now, KeyCode::Right);
    let screen = press(&mut app, &mut term, &mut now, KeyCode::Right);
    assert!(screen.contains("Cost: 19.6 a month"), "{screen}");
    press(&mut app, &mut term, &mut now, KeyCode::Tab);
    let screen = press(&mut app, &mut term, &mut now, KeyCode::Enter);
    assert_eq!(sent_texts(&mut app), ["Deploy 14 pods"]);
    // Sent, the card is printed as it was left, and the keys are the prompt's again.
    assert!(screen.contains("Cost: 19.6 a month"), "{screen}");
    assert!(!screen.contains("tab to use"), "{screen}");
}

#[test]
fn what_a_press_sends_with_data_reaches_the_model_with_the_data_as_json() {
    let data = flowdown_widgets::Value::record([(
        "pods".to_owned(),
        flowdown_widgets::Value::Number(14.0),
    )]);
    assert_eq!(
        said("My config".into(), Some(&data)),
        "My config\n{\"pods\":14}"
    );
    assert_eq!(said("Go".into(), None), "Go");
}

#[test]
fn esc_gives_the_keys_back_to_the_prompt_and_typing_goes_there() {
    let (mut app, mut term, mut now) = answered();
    press(&mut app, &mut term, &mut now, KeyCode::Tab);
    press(&mut app, &mut term, &mut now, KeyCode::Esc);
    let screen = press(&mut app, &mut term, &mut now, KeyCode::Char('h'));
    assert!(screen.contains("tab to use"), "{screen}");
    assert_eq!(app.composer.text(), "h");
}

#[test]
fn a_message_typed_under_a_worked_answer_prints_it_and_the_tasks_end_in_order() {
    let (mut app, mut term, mut now) = answered();
    for c in "next".chars() {
        press(&mut app, &mut term, &mut now, KeyCode::Char(c));
    }
    let screen = press(&mut app, &mut term, &mut now, KeyCode::Enter);
    assert_eq!(sent_texts(&mut app), ["next"]);
    let card = screen.find("Cost: 16.8").expect(&screen);
    let done = screen.rfind("Worked for").expect(&screen);
    assert!(
        card < done,
        "the task's end comes after the answer: {screen}"
    );
}
