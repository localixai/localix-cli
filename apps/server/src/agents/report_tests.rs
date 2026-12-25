use super::*;

/// What `report`, of a check run in `/work/shop`, reads as.
fn read(report: &str) -> String {
    told(report, Path::new("/work/shop"))
}

#[test]
fn a_place_in_the_workspace_is_named_from_its_root_and_nothing_else_is_changed() {
    let said = read(
        "Exit code: 1\nOutput:\nat f (/work/shop/src/a.ts:3:9)\nat g (/work/shops/b.ts:1:1)\n\
         Expected: \"/work/shop/src/a\"\nReceived: \"src/a\"",
    );
    assert!(said.contains("at f (src/a.ts:3:9)"), "{said}");
    assert!(
        said.contains("at g (/work/shops/b.ts:1:1)"),
        "another folder: {said}"
    );
    // What a test compares reads as it was.
    assert!(said.contains("Expected: \"/work/shop/src/a\""), "{said}");
    let url = "Exit code: 1\nOutput:\nGET https://x.y:80/z";
    assert!(told(url, Path::new("/")).contains(url));
}

#[test]
fn what_a_check_says_of_every_test_is_told_once() {
    // As a suite says it of code that is not written yet.
    let test = |name: &str| {
        format!(
            "1 | export function f() {{\n2 |   throw no();\n          ^\nerror: not written\n(fail) {name}\n"
        )
    };
    let report = format!(
        "Exit code: 1\nOutput:\n{}{}{}",
        test("one"),
        test("two"),
        test("three")
    );
    let said = read(&report);
    assert_eq!(said.matches("error: not written").count(), 1, "{said}");
    for told in ["(fail) one", "(fail) two", "(fail) three"] {
        assert!(said.contains(told), "{said}");
    }
    // It is marked where it stands, and named by its mark where it comes again.
    assert!(said.contains("[#1]\n1 | export function f() {"), "{said}");
    assert_eq!(said.matches("[#1 again: 4 lines]").count(), 2, "{said}");
}

/// A failure as bun tells it: a line all of them begin with, and the values.
fn failure(name: &str, expected: &str, received: &str) -> String {
    format!(
        "error: expect(received).toBe(expected)\n\nExpected: {expected}\nReceived: {received}\n\n(fail) {name}\n"
    )
}

#[test]
fn a_repeat_names_the_one_place_it_is_of() {
    // Two that begin alike and tell other values: the third is the first's, not the nearest's.
    let report = format!(
        "Exit code: 1\nOutput:\n{}{}{}",
        failure("one", "true", "false"),
        failure("two", "3", "4"),
        failure("three", "true", "false")
    );
    let said = read(&report);
    let first = "[#1]\nerror: expect(received).toBe(expected)\n\nExpected: true\nReceived: false";
    assert!(said.contains(first), "{said}");
    assert!(said.contains("[#1 again: 5 lines]\n(fail) three"), "{said}");
}

#[test]
fn what_stands_for_a_repeat_is_never_cut_away() {
    // The first of eighty equal failures falls in the middle of a report too long to tell whole.
    let setup: Vec<String> = (0..40)
        .map(|n| format!("setup {n} {}\n", "y".repeat(100)))
        .collect();
    let failures: Vec<String> = (0..80)
        .map(|n| {
            let told = failure(&format!("test {n}"), "a config", "undefined");
            format!("{told}{}\n", format!("console {n} ").repeat(12))
        })
        .collect();
    let said = read(&format!(
        "Exit code: 1\nOutput:\n{}{}",
        setup.concat(),
        failures.concat()
    ));
    assert!(said.contains("lines left out]"), "{said}");
    assert_eq!(said.matches("Expected: a config").count(), 1, "{said}");
    assert!(said.contains("[#1 again: 5 lines]"), "{said}");
}

#[test]
fn a_line_or_two_said_again_stay() {
    // A diff's lines mean what they do by where they stand.
    let report = "Exit code: 1\nOutput:\n- a\n+ b\n(fail) one\n- a\n+ b\n(fail) two";
    assert!(read(report).contains(report));
}

#[test]
fn a_check_that_prints_much_is_told_by_its_start_and_its_end() {
    let lines: Vec<String> = (0..2_000).map(|n| format!("failure {n} é")).collect();
    let told = short(&lines.join("\n"));
    assert!(told.len() < MOST_TOLD + 100, "{}", told.len());
    assert!(told.starts_with("failure 0 é\nfailure 1 é\n"), "{told}");
    assert!(told.ends_with("failure 1998 é\nfailure 1999 é"), "{told}");
    // How much is left out is said, between whole lines.
    let kept = told.matches("failure").count();
    let cut = format!("\n[{} lines left out]\n", 2_000 - kept);
    assert!(told.contains(&cut), "{cut} is not in {told}");
    assert_eq!(short("Exit code: 1\n1 fail"), "Exit code: 1\n1 fail");
}
