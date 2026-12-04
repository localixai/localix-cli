use super::*;

#[test]
fn a_label_not_defined_yet_waits_and_one_defined_does_not() {
    assert_eq!(
        waiting("See [the guide][g] and [docs].\n"),
        ["[the guide", "[docs"]
    );
    assert_eq!(
        waiting("See [the guide][g].\n\n[g]: https://a.example\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        waiting("See [Docs].\n\n[docs]: https://a.example\n"),
        Vec::<String>::new()
    );
    assert_eq!(waiting("See [it][].\n"), ["[it"]);
}

#[test]
fn links_with_addresses_tasks_footnotes_code_and_expressions_never_wait() {
    let text = "A [link](https://a.example), ![a picture](p.png), a note[^1], `[i]`, $[0, 1]$,\n\
                [red]{.red} words, {[1, 2].length} items\n\n- [ ] todo\n- [x] done\n\n\
                > [!NOTE]\n> said\n\n```\nlet a = [1];\n```\n\n<chart data={[1, 2]} />\n";
    assert_eq!(waiting(text), Vec::<String>::new());
}

#[test]
fn a_last_line_that_may_be_a_definition_is_left_out_until_it_ends() {
    assert_eq!(written("See [g].\n\n[g]: https://a.exa"), "See [g].\n\n");
    assert_eq!(written("See [g].\n\n[g"), "See [g].\n\n");
    assert_eq!(
        written("See [g].\n\n[g]: https://a.example\n"),
        "See [g].\n\n[g]: https://a.example\n"
    );
    assert_eq!(written("[a link](https://a.ex"), "[a link](https://a.ex");
}
