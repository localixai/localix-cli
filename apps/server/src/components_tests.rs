use flowdown_widgets::{Section, Sections};
use serde_json::json;

use super::*;

#[test]
fn nothing_set_teaches_no_component_only_the_forms() {
    // Every component's tags are a long part of each request's prompt: asked for, never assumed.
    assert_eq!(chosen(None, true), Sections::none());
    assert_eq!(chosen(None, false), Sections::none());
}

#[test]
fn true_teaches_every_part_to_a_session_and_the_still_ones_to_a_printed_answer() {
    assert_eq!(chosen(Some(&json!(true)), true), Sections::all());
    let printed = chosen(Some(&json!(true)), false);
    assert!(printed.has(Section::Figures) && printed.has(Section::Layout));
    assert!(!printed.has(Section::Input) && !printed.has(Section::Actions));
}

#[test]
fn a_list_chooses_its_sections_by_name_and_false_none() {
    let setting = json!(["figures", "input", "no such part"]);
    assert_eq!(
        chosen(Some(&setting), true),
        Sections::of(&[Section::Figures, Section::Input])
    );
    assert_eq!(chosen(Some(&json!(false)), true), Sections::none());
    assert_eq!(chosen(Some(&json!(true)), true), Sections::all());
}

#[test]
fn with_no_component_the_model_is_taught_the_forms_alone_and_with_some_their_tags_too() {
    assert_eq!(prompt(Sections::none()), flowdown::prompt());
    let taught = prompt(Sections::of(&[Section::Input]));
    assert!(
        taught.contains("<slider") && taught.contains("# Components"),
        "{taught}"
    );
    assert!(!taught.contains("<chart"), "{taught}");
    assert!(prompt(Sections::all()).contains("<chart"));
}
