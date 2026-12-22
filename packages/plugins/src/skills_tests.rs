use super::*;
use crate::tests::folder;

fn skills_of(files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let root = folder("skills");
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut reported = vec![];
    let skills = read(&root, &mut |path: &Path, _: String| {
        let path = path.strip_prefix(&root).unwrap().display().to_string();
        reported.push(path.replace(std::path::MAIN_SEPARATOR, "/"));
    });
    (
        skills.into_iter().map(|skill| skill.name).collect(),
        reported,
    )
}

#[test]
fn a_valid_skill_is_listed_and_an_invalid_one_reported_by_its_folder() {
    let (names, reported) = skills_of(&[
        (
            "skills/good/SKILL.md",
            "---\nname: good\ndescription: Does.\n---\n",
        ),
        (
            "skills/Bad/SKILL.md",
            "---\nname: Bad\ndescription: Does.\n---\n",
        ),
        (
            "skills/other/SKILL.md",
            "---\nname: else\ndescription: Does.\n---\n",
        ),
        (
            "skills/extra/SKILL.md",
            "---\nname: extra\ndescription: Does.\nversion: 1\n---\n",
        ),
        (
            "skills/deep/inner/SKILL.md",
            "---\nname: inner\ndescription: Does.\n---\n",
        ),
        (
            "skills/SKILL.md",
            "---\nname: skills\ndescription: Does.\n---\n",
        ),
    ]);
    assert_eq!(names, ["good"]);
    assert_eq!(reported, ["skills/Bad", "skills/extra", "skills/other"]);
}

#[test]
fn names_follow_agent_skills() {
    assert!(named("pdf2-v3", "pdf2-v3").is_ok());
    for (name, dir) in [
        ("-a", "-a"),
        ("a-", "a-"),
        ("a--b", "a--b"),
        ("a_b", "a_b"),
        ("a", "b"),
    ] {
        assert!(named(name, dir).is_err(), "{name}");
    }
}
