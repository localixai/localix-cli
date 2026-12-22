use super::*;
use crate::testing::Scratch;

#[test]
fn a_folder_is_made_with_those_above_it_and_is_ours() {
    let root = Scratch::new();
    let inner = root.path().join("a/b");
    folder(&inner).unwrap();
    folder(&inner).unwrap();
    assert!(mine(&inner));
    assert!(!mine(&root.path().join("none")));
    std::fs::write(root.path().join("file"), "").unwrap();
    assert!(!mine(&root.path().join("file")));
}
