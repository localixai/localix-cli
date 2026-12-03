use super::*;

fn text(value: &str) -> Yaml {
    Yaml::Text(value.into())
}

#[test]
fn scalars_quotes_blocks_and_maps_are_read() {
    let fields = parse(
        "---\nname: pdf\ndescription: 'It''s here' # note\nlong: >-\n  one\n  two\n\
         metadata:\n  version: \"1.0\"\n  author: me\nempty:\n---\nBody\n",
    )
    .unwrap();
    assert_eq!(
        fields,
        [
            ("name".into(), text("pdf")),
            ("description".into(), text("It's here")),
            ("long".into(), text("one two")),
            (
                "metadata".into(),
                Yaml::Map(vec![
                    ("version".into(), text("1.0")),
                    ("author".into(), text("me"))
                ])
            ),
            ("empty".into(), Yaml::Null),
        ]
    );
}

#[test]
fn what_is_not_yaml_frontmatter_is_an_error() {
    for broken in [
        "# no frontmatter\n",
        "---\nname: never closed\n",
        "---\ndescription: [unbalanced\n---\n",
        "---\nname: 'open\n---\n",
        "---\nname: a\nname: b\n---\n",
        "---\n\tname: tab\n---\n",
        "---\njust words\n---\n",
    ] {
        assert!(parse(broken).is_err(), "{broken:?}");
    }
}

#[test]
fn a_flow_collection_is_never_text() {
    let fields = parse("---\ntags: [a, b]\n---\n").unwrap();
    assert_eq!(fields, [("tags".into(), Yaml::Other)]);
}

#[test]
fn a_flow_mapping_of_scalars_is_a_mapping() {
    let fields = parse("---\nmetadata: {author: me, \"team\": 'a, b'} # who\n---\n").unwrap();
    let map = Yaml::Map(vec![
        ("author".into(), text("me")),
        ("team".into(), text("a, b")),
    ]);
    assert_eq!(fields, [("metadata".into(), map)]);
    let nested = parse("---\nmetadata: {a: [1]}\n---\n").unwrap();
    assert_eq!(nested, [("metadata".into(), Yaml::Other)]);
}

#[test]
fn quotes_over_lines_tags_anchors_and_tabs_are_read() {
    let fields = parse(
        "---\ndescription: \"Reads PDFs\n  and forms.\"\nname: !!str pdf\nlicense: &l MIT\n\
         compatibility:\tany\n---\n",
    )
    .unwrap();
    assert_eq!(
        fields,
        [
            ("description".into(), text("Reads PDFs and forms.")),
            ("name".into(), text("pdf")),
            ("license".into(), text("MIT")),
            ("compatibility".into(), text("any")),
        ]
    );
}

#[test]
fn a_mapping_inside_a_plain_scalar_is_an_error() {
    for broken in [
        "---\ndescription: Use it: when asked\n---\n",
        "---\ndescription: Use it\n  when: asked\n---\n",
        "---\ndescription: ends with a colon:\n---\n",
    ] {
        assert!(parse(broken).is_err(), "{broken:?}");
    }
    let fine = parse("---\ndescription: see https://x.dev/a:b\n---\n").unwrap();
    assert_eq!(
        fine,
        [("description".into(), text("see https://x.dev/a:b"))]
    );
}
