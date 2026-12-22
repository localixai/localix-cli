use super::*;
use crate::tests::folder;

#[test]
fn a_command_is_a_bare_name_or_a_path_inside_the_root() {
    let root = folder("place");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin/run"), "").unwrap();
    assert_eq!(program(&root, "node"), Ok(Program::Bare("node".into())));
    assert_eq!(
        program(&root, "./bin/run"),
        Ok(Program::At(root.join("bin/run")))
    );
    assert_eq!(
        program(&root, "./bin/later"),
        Ok(Program::At(root.join("bin/later")))
    );
    for wrong in [
        "../x",
        "bin/run",
        "/bin/sh",
        "./../x",
        "",
        "${PLUGIN_ROOT}/bin/run",
    ] {
        assert!(program(&root, wrong).is_err(), "{wrong}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_root_is_outside_and_one_within_is_not() {
    let root = folder("place");
    let elsewhere = folder("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, root.join("out")).unwrap();
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::os::unix::fs::symlink(root.join("real"), root.join("in")).unwrap();
    assert_eq!(
        fixed(&root, "out", Kind::Folder),
        Err("out resolves outside the plugin".into())
    );
    assert_eq!(
        fixed(&root, "in", Kind::Folder),
        Ok(Some(root.join("real")))
    );
    assert_eq!(fixed(&root, "none", Kind::File), Ok(None));
    assert_eq!(
        fixed(&root, "real", Kind::File),
        Err("real is not a file".into())
    );
}
