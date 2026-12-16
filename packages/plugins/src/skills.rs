//! Skills (§7.1): each folder right under `skills/` whose `SKILL.md` is a regular file inside the
//! plugin is one skill, nothing deeper; it is used when it conforms to the Agent Skills
//! specification (agentskills.io/specification), else skipped and reported by its folder.

mod front;

use std::path::{Path, PathBuf};

use front::Yaml;

use crate::place::{self, Kind};

/// A skill the model may use (G3): listed by its name and description, read where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// Its `SKILL.md`, absolute, under the plugin's root.
    pub path: PathBuf,
}

/// The frontmatter fields Agent Skills defines; any other makes the skill invalid.
const FIELDS: [&str; 6] = [
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
];

/// The skills of the plugin at `root`, in their folders' order; what is skipped said to
/// `report` with where it is.
pub(crate) fn read(root: &Path, report: &mut dyn FnMut(&Path, String)) -> Vec<Skill> {
    let folder = match place::fixed(root, "skills", Kind::Folder) {
        Ok(Some(folder)) => folder,
        Ok(None) => return vec![],
        Err(why) => {
            report(root, format!("{why}: its skills are not loaded"));
            return vec![];
        }
    };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        report(
            root,
            "skills cannot be read: its skills are not loaded".into(),
        );
        return vec![];
    };
    let mut names: Vec<String> = (entries.flatten())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort_unstable();
    let listed = root.join("skills");
    let mut skills = vec![];
    for name in names {
        let dir = listed.join(&name);
        let file = dir.join("SKILL.md");
        // A folder that links outside the root is never read (§4.1), whatever it holds.
        let Some(inner) = place::inside(root, &folder.join(&name)) else {
            report(
                &dir,
                "the skill is skipped: its folder resolves outside the plugin".into(),
            );
            continue;
        };
        // Named exactly `SKILL.md`, on a file system that ignores case too.
        let named = std::fs::read_dir(inner)
            .is_ok_and(|entries| (entries.flatten()).any(|entry| entry.file_name() == "SKILL.md"));
        if !named {
            continue;
        }
        match one(root, &name, &file) {
            Ok(skill) => skills.push(skill),
            Err(why) => report(&dir, format!("the skill is skipped: {why}")),
        }
    }
    skills
}

/// The skill in the folder `name` whose `SKILL.md` is `file`, or why it is not one.
fn one(root: &Path, name: &str, file: &Path) -> Result<Skill, String> {
    let real = place::inside(root, file).ok_or("its SKILL.md resolves outside the plugin")?;
    if !real.is_file() {
        return Err("its SKILL.md is not a file".into());
    }
    let text = std::fs::read_to_string(&real)
        .map_err(|error| format!("SKILL.md cannot be read: {error}"))?;
    let fields = front::parse(&text)?;
    if let Some((unknown, _)) = fields
        .iter()
        .find(|(key, _)| !FIELDS.contains(&key.as_str()))
    {
        return Err(format!(
            "its frontmatter has a field Agent Skills does not define: {unknown}"
        ));
    }
    let field = |key: &str| {
        fields
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, v)| v)
    };
    let skill_name = text_of(field("name"), "name", 64)?.ok_or("it has no name")?;
    named(&skill_name, name)?;
    let description =
        text_of(field("description"), "description", 1024)?.ok_or("it has no description")?;
    text_of(field("compatibility"), "compatibility", 500)?;
    text_of(field("license"), "license", usize::MAX)?;
    text_of(field("allowed-tools"), "allowed-tools", usize::MAX)?;
    match field("metadata") {
        None | Some(Yaml::Null) => {}
        Some(Yaml::Map(pairs)) if pairs.iter().all(|(_, v)| matches!(v, Yaml::Text(_))) => {}
        Some(Yaml::Map(_) | Yaml::Text(_) | Yaml::Other) => {
            return Err("its metadata is not a mapping of strings".into());
        }
    }
    Ok(Skill {
        name: skill_name,
        description,
        path: file.to_path_buf(),
    })
}

/// The text of a field given as `value`, 1 to `most` characters; `None` when it is not given.
fn text_of(value: Option<&Yaml>, field: &str, most: usize) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(Yaml::Text(text)) if (1..=most).contains(&text.chars().count()) => {
            Ok(Some(text.clone()))
        }
        Some(Yaml::Text(_)) => Err(format!("its {field} is not 1 to {most} characters")),
        Some(Yaml::Null | Yaml::Map(_) | Yaml::Other) => Err(format!("its {field} is not text")),
    }
}

/// Whether `name` is a skill's name (lowercase letters, digits and single inner hyphens) that
/// matches its folder's `dir`.
fn named(name: &str, dir: &str) -> Result<(), String> {
    let chars = name
        .chars()
        .all(|c| c == '-' || c.is_lowercase() || c.is_numeric());
    let hyphens = !name.starts_with('-') && !name.ends_with('-') && !name.contains("--");
    if !chars || !hyphens {
        return Err(format!(
            "its name {name} is not lowercase letters, digits and single inner hyphens"
        ));
    }
    match name == dir {
        true => Ok(()),
        false => Err(format!("its name {name} is not its folder's, {dir}")),
    }
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
