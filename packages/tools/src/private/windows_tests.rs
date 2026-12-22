use super::*;
use crate::testing::Scratch;

/// What is made in the folder is the person's too: the list is inherited, whole.
#[test]
fn a_folder_is_given_its_own_list_once_and_what_is_in_it_inherits() {
    let root = Scratch::new();
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let name = wide(root.path());
    assert!(
        !protected(&name).unwrap(),
        "it starts with the list above it"
    );
    protect(root.path()).unwrap();
    assert!(protected(&name).unwrap());
    protect(root.path()).unwrap();
    let file = root.path().join("key");
    std::fs::write(&file, "secret").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "secret");
    assert!(!protected(&wide(&file)).unwrap(), "inherited, not its own");
}

#[test]
fn the_user_is_named_by_an_id() {
    assert!(user().unwrap().starts_with("S-1-"));
}
