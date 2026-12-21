//! Which parts of Generative Markdown (flowdown's components: cards, figures, controls) the model
//! is taught to answer with. The person chooses them as `widgets` in `settings.json`: `true` for
//! every one, a list of sections by name (`colors`, `layout`, `figures`, `input`, `forms`,
//! `state`, `logic`, `actions`, `practice`), or `false` or nothing for none: their tags are a
//! long part of every request's prompt, so they are taught only when asked for. A session's
//! interface works every one; an answer printed once to a terminal is not worked, so it is taught
//! only the parts that draw without a hand on them.

use flowdown_widgets::{Section, Sections};
use serde_json::Value;

/// The parts drawn without a hand on them: no control, no action.
const STILL: [Section; 5] = [
    Section::Colors,
    Section::Layout,
    Section::Figures,
    Section::State,
    Section::Logic,
];

/// The sections `setting` (the value of `widgets` in the settings, if any) chooses, for an
/// answer a person works (`worked`) or one printed once.
pub(crate) fn chosen(setting: Option<&Value>, worked: bool) -> Sections {
    let named: Vec<Section> = match setting {
        Some(Value::Bool(true)) => Section::ALL.to_vec(),
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .filter_map(Section::from_name)
            .collect(),
        Some(_) | None => vec![],
    };
    let kept = named
        .into_iter()
        .filter(|section| worked || STILL.contains(section));
    Sections::of(&kept.collect::<Vec<_>>())
}

/// The sections the person's settings choose.
pub(crate) fn from_settings(worked: bool) -> Sections {
    let settings = crate::choice::settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    chosen(settings.as_ref().and_then(|s| s.get("widgets")), worked)
}

/// The section of the system prompt on the answer's forms: flowdown's alone with no component,
/// else flowdown's and the chosen components', each line once.
pub(crate) fn prompt(sections: Sections) -> String {
    if sections == Sections::none() {
        return flowdown::prompt().to_owned();
    }
    flowdown_widgets::Catalog::new(sections).prompt()
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod tests;
