use contracts::catalog::Pdf;
use serde_json::json;

use super::*;
use crate::{CHAT_COMPLETIONS, Catalog, RESPONSES};

fn taking(input: &[&str]) -> Model {
    let model = json!({"name": "M", "modalities": {"input": input, "output": ["text"]}});
    serde_json::from_value(model).unwrap()
}

#[test]
fn a_model_sees_what_the_catalog_says_it_takes() {
    assert_eq!(of("m", &taking(&["text"])), None, "it only reads");
    // As a router's alias says it, and by each kind of file.
    for input in [&["text", "image"][..], &["image/png", "image/jpeg", "text"]] {
        assert_eq!(of("m", &taking(input)).unwrap().pdf, Pdf::Refused);
    }
    let both = of("m", &taking(&["text", "image", "application/pdf"]));
    assert_eq!(both.unwrap().pdf, Pdf::Taken);
}

#[test]
fn a_family_is_known_by_its_name_under_any_host() {
    let seen = |id: &str| of(id, &taking(&["image"])).unwrap();
    let own = seen("claude-opus-5-6");
    assert_eq!(seen("anthropic/claude-opus-5.6"), own);
    assert_eq!(seen("Claude-Opus-5-6"), own);
    assert_ne!(seen("claude-haiku-4-5"), own, "the older ones see less");
    assert_ne!(seen("claude-opus-4-6"), own, "4.6 sees 1568");
    assert_eq!(seen("claude-opus-4-7"), own, "4.7 sees 2576");
    assert_eq!(seen("anthropic/claude-opus-4.7"), own, "dotted 4.7 too");
    assert_eq!(seen("claude-opus-4-8"), own, "4.8 sees 2576");
    assert_eq!(
        seen("accounts/fireworks/models/qwen4-max"),
        seen("Qwen/Qwen4-Max")
    );
}

#[test]
fn a_model_no_one_has_heard_of_is_given_the_size_every_model_sees() {
    let seen = |id: &str| of(id, &taking(&["image"])).unwrap();
    let new = seen("lab/new-1");
    assert_eq!((new.side, new.area), (SIDE, AREA));
    // The next of a family is taken for one of it, by its name.
    assert_eq!(seen("claude-opus-9"), seen("claude-opus-5-6"));
    assert_ne!(seen("claude-opus-9"), new);
}

#[test]
fn every_row_is_a_family_the_catalog_has_and_is_reached() {
    let catalog = Catalog::built_in();
    let row = |id: &str| FAMILIES.iter().find(|(part, ..)| id.contains(part));
    let mut seen = std::collections::BTreeSet::new();
    for provider in catalog.ids() {
        for protocol in [CHAT_COMPLETIONS, RESPONSES] {
            let served = catalog.served(provider, protocol);
            let sees = served.iter().filter(|model| model.sight.is_some());
            seen.extend(
                sees.filter_map(|model| row(&model.id))
                    .map(|(part, ..)| *part),
            );
        }
    }
    for (name, ..) in FAMILIES {
        assert!(seen.contains(name), "no model that sees is a {name}");
    }
}
