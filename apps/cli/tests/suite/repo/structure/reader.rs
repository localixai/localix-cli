//! The reader the structure rules stand on, held to a small crate written for it: a rule that
//! reads the code wrong would pass whatever the code does.

use std::collections::BTreeSet;

use super::source::{Source, of};

/// A crate of these files, read.
fn crate_of(files: &[(&str, &str)]) -> Source {
    let texts = files
        .iter()
        .map(|(name, text)| (name.into(), (*text).to_owned()));
    of(texts.collect())
}

/// `from -> to::name` of all a crate's modules take of each other.
fn taken(files: &[(&str, &str)]) -> BTreeSet<String> {
    (crate_of(files).taken.into_iter())
        .map(|taken| format!("{} -> {}::{}", taken.from, taken.to, taken.name))
        .collect()
}

fn set(of: &[&str]) -> BTreeSet<String> {
    of.iter().map(|one| (*one).to_owned()).collect()
}

const ROOT: (&str, &str) = ("lib.rs", "mod a; mod b; mod c; pub use b::Given;");

#[test]
fn an_import_a_path_and_a_macro_name_a_module() {
    let a = "use crate::b::{One, deep::Two as Other};
        fn f() { crate::c::three(); println!(\"{}\", crate::c::FOUR); }";
    let found = taken(&[ROOT, ("a.rs", a), ("b.rs", ""), ("c.rs", "")]);
    assert_eq!(
        found,
        set(&[
            "a -> b::One",
            "a -> b::deep",
            "a -> c::three",
            "a -> c::FOUR"
        ])
    );
}

#[test]
fn a_name_the_root_gives_is_of_its_module() {
    let found = taken(&[
        ROOT,
        ("a.rs", "use crate::Given;"),
        ("b.rs", ""),
        ("c.rs", ""),
    ]);
    assert_eq!(found, set(&["a -> b::Given"]));
}

#[test]
fn a_module_imported_whole_is_what_is_taken_through_it() {
    let a = "use crate::{b::{self, Two}, c}; fn f(_: b::Event) { let c = 1; }";
    let found = taken(&[ROOT, ("a.rs", a), ("b.rs", ""), ("c.rs", "")]);
    assert_eq!(found, set(&["a -> b::Event", "a -> b::Two", "a -> c::c"]));
}

#[test]
fn a_path_up_to_the_root_is_read_as_one_from_it() {
    let inner = "use super::super::b::One; use super::own; use super::super::Given;";
    let found = taken(&[
        ROOT,
        ("a.rs", "mod inner;"),
        ("a/inner.rs", inner),
        ("b.rs", ""),
        ("c.rs", ""),
    ]);
    assert_eq!(found, set(&["a -> b::One", "a -> b::Given"]));
}

#[test]
fn a_comment_a_string_and_a_test_name_nothing() {
    let a = "// crate::b::One
        const S: &str = \"crate::b::One\";
        #[cfg(test)] mod tests { use crate::b::One; }
        #[cfg(test)] mod fakes;
        #[cfg(test)] #[path = \"odd.rs\"] mod named;";
    let test = "use crate::c::Two;";
    let found = taken(&[
        ROOT,
        ("a.rs", a),
        ("a/fakes.rs", test),
        ("a/fakes/deeper.rs", test),
        ("odd.rs", test),
        ("b.rs", ""),
        ("c.rs", ""),
    ]);
    assert_eq!(found, BTreeSet::new());
}

#[test]
fn methods_add_up_over_files_and_a_traits_do_not() {
    let a = "pub struct T; impl T { fn one() {} const N: u8 = 1; } impl Drop for T { fn drop(&mut self) {} }";
    let more = "impl super::T { fn two() {} fn three() {} }";
    let source = crate_of(&[
        ROOT,
        ("a.rs", a),
        ("a/more.rs", more),
        ("b.rs", ""),
        ("c.rs", ""),
    ]);
    assert_eq!(
        source.methods.into_iter().collect::<Vec<_>>(),
        [("a::T".to_owned(), 3)]
    );
}

#[test]
fn a_lint_set_aside_is_counted_wherever_the_attribute_is() {
    let a =
        "#[allow(dead_code, clippy::x, reason = \"r\")] fn f() { #[expect(clippy::x)] let a = 1; }
        #[cfg_attr(unix, expect(clippy::y, reason = \"r\"))] struct S;
        fn g() { h().expect(clippy::z); }
        #[cfg(test)] mod tests { #[allow(clippy::x)] fn t() {} }";
    let source = crate_of(&[ROOT, ("a.rs", a), ("b.rs", ""), ("c.rs", "")]);
    let counted: Vec<(String, usize)> = source.exceptions.into_iter().collect();
    let told = [("clippy::x", 2), ("clippy::y", 1), ("dead_code", 1)];
    assert_eq!(counted, told.map(|(lint, n)| (lint.to_owned(), n)));
}
