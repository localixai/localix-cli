use super::*;

/// The model's report and the person's of a program that printed `printed` and `ended` so.
fn came(made: Made, ended: End, printed: &str) -> Result<ToolOutput, String> {
    let mut output = Output::new(std::env::temp_dir());
    output.push(printed.as_bytes());
    let came = made.report(ended, output);
    came.map_err(|why| why.to_string())
}

/// One that did its work and left no variable.
fn well() -> End {
    End {
        why: None,
        left: Some(vec![]),
    }
}

fn failed(why: &str, left: &[&str]) -> End {
    End {
        why: Some(why.into()),
        left: Some(left.iter().map(|name| (*name).to_owned()).collect()),
    }
}

#[test]
fn the_model_reads_what_a_program_printed_and_the_person_its_calls_too() {
    let mut made = Made::default();
    (0..12).for_each(|_| made.done("shop.get_order".into()));
    made.done("sh".into());
    made.added("\n\nMind the refunds.\n");
    let output = came(made, well(), "3 paid\n").unwrap();
    assert_eq!(output.report, "3 paid\n\nMind the refunds.");
    let shown = "3 paid\n\nMind the refunds.\nCalls: sh, shop.get_order ×12";
    assert_eq!(output.shown, shown);
    let silent = came(Made::default(), well(), "").unwrap();
    assert_eq!(silent.report, NOTHING);
    assert_eq!(silent.shown, NOTHING);
}

#[test]
fn a_program_that_failed_says_why_first_then_what_is_done_and_what_is_left_of_it() {
    let mut made = Made::default();
    (0..2).for_each(|_| made.done("shop.get_order".into()));
    let report = came(made, failed("TypeError: x", &["all", "rows"]), "half\n").unwrap_err();
    let done = "The calls it had made are done, so do not repeat what they changed: ";
    let left = "Its variables are there for the next program: all, rows";
    assert_eq!(
        report,
        format!(
            "The program failed: TypeError: x\n\n{done}shop.get_order ×2\n\n{left}\n\n\
             It had printed:\nhalf"
        )
    );
    let report = came(Made::default(), failed("it threw 5", &[]), "").unwrap_err();
    assert_eq!(report, "The program failed: it threw 5");
}

#[test]
fn the_model_is_told_what_a_program_left_for_the_next_and_the_person_is_not() {
    let kept = |names: &[&str]| End {
        why: None,
        left: Some(names.iter().map(|name| (*name).to_owned()).collect()),
    };
    let mut made = Made::default();
    made.done("shop.get_order".into());
    let output = came(made, kept(&["all", "rows"]), "3 paid\n").unwrap();
    let left = "Its variables are there for the next program: all, rows";
    assert_eq!(output.report, format!("3 paid\n\n{left}"));
    assert_eq!(output.shown, "3 paid\nCalls: shop.get_order");
    // One that printed nothing is told so all the same.
    let silent = came(Made::default(), kept(&["all"]), "").unwrap();
    assert_eq!(
        silent.report,
        format!(
            "{NOTHING}\n\n{}",
            "Its variables are there for the next program: all"
        )
    );
    assert_eq!(silent.shown, NOTHING);
}

#[test]
fn variables_that_went_with_the_engine_are_said_to_be_gone() {
    let gone = "The variables are gone, those of the programs before it too.";
    let stopped = End {
        why: Some("it was stopped".into()),
        left: None,
    };
    let report = came(Made::default(), stopped, "").unwrap_err();
    assert_eq!(
        report,
        format!("The program failed: it was stopped\n\n{gone}")
    );
    // One that did its work may have left no room for another.
    let output = came(Made::default(), End::default(), "done").unwrap();
    assert_eq!(output.report, format!("done\n\n{gone}"));
}

#[test]
fn calls_nothing_says_the_outcome_of_are_told_as_such() {
    let mut made = Made::default();
    made.done("shop.refund".into());
    (1..=7).for_each(|at| made.unknown("shop.refund", &format!("{{\"id\":\"o{at}\"}}")));
    let report = came(made, failed("it was stopped", &[]), "").unwrap_err();
    let done = "do not repeat what they changed: shop.refund\n";
    let unknown = "may have been done or not: shop.refund({\"id\":\"o1\"}), ";
    assert!(
        report.contains(done) && report.contains(unknown),
        "{report}"
    );
    assert!(report.contains("{\"id\":\"o5\"}) and 2 more"), "{report}");
}

#[test]
fn what_a_command_says_aside_and_what_was_taken_out_reach_the_model() {
    let mut made = Made::default();
    made.aside("cat missing | head", "\n");
    made.aside("cat missing | head", "cat: missing: No such file\n");
    let long = format!("{}the end", "x".repeat(900));
    made.aside(&"y".repeat(900), &long);
    made.redacted();
    let output = came(made, well(), "\n").unwrap();
    let start = "Said on stderr by `cat missing | head`: cat: missing: No such file\nand by `yyy";
    assert!(output.report.starts_with(start), "{}", output.report);
    assert!(
        output.report.contains("xthe end\n\n`[REDACTED]` stands"),
        "{}",
        output.report
    );
    assert!(output.report.chars().count() < 800, "{}", output.report);
}
