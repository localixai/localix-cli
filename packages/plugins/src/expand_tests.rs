use std::path::Path;

use super::expand;

#[test]
fn only_the_two_placeholders_expand_once() {
    let (root, data) = (Path::new("/r/${PLUGIN_DATA}"), Path::new("/d"));
    let cases = [
        ("${PLUGIN_ROOT}/x", "/r/${PLUGIN_DATA}/x"),
        ("--state=${PLUGIN_DATA}/s", "--state=/d/s"),
        (
            "$HOME ${HOME} ${PLUGIN_ROOT ${plugin_data}",
            "$HOME ${HOME} ${PLUGIN_ROOT ${plugin_data}",
        ),
        (
            "${PLUGIN_ROOT}${PLUGIN_ROOT}",
            "/r/${PLUGIN_DATA}/r/${PLUGIN_DATA}",
        ),
        ("${", "${"),
    ];
    for (text, expanded) in cases {
        assert_eq!(expand(text, root, data), expanded, "{text}");
    }
}
