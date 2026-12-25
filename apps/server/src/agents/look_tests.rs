use super::*;

fn part(name: &str, file: &str) -> Part {
    Part {
        name: Some(name.into()),
        task: "mend it".into(),
        files: vec![file.into()],
        common: vec![],
        check: None,
        first: None,
        beside: vec![],
    }
}

/// Which of `cart` and `date-utils` an answer has begun.
fn begun(said: &str) -> Vec<String> {
    let right = vec![
        part("cart", "src/cart.ts"),
        part("date-utils", "src/date_utils.ts"),
    ];
    let answer = sorted(right, Some(said));
    assert_eq!(answer.more.len() + answer.right.len(), 2, "{said}");
    answer.more.iter().map(Part::called).collect()
}

#[test]
fn none_and_names_alone_are_an_answer() {
    for none in ["none", "None.", "`none`", " NONE \n"] {
        assert!(begun(none).is_empty(), "{none}");
    }
    assert_eq!(begun("`cart`"), ["cart"]);
    assert_eq!(begun("- cart"), ["cart"]);
    // As the model wrote it, or by its file.
    assert_eq!(begun("date_utils"), ["date-utils"]);
    assert_eq!(begun("src/date_utils.ts"), ["date-utils"]);
    assert_eq!(begun("cart, date_utils"), ["cart", "date-utils"]);
    assert_eq!(begun("cart and date-utils."), ["cart", "date-utils"]);
}

#[test]
fn an_answer_that_says_more_drops_nothing() {
    for said in [
        "",
        "None of them, except `cart`, which needs a new function.",
        "None but cart",
        "cart needs a new function",
        "cart, money",
    ] {
        assert_eq!(begun(said), ["cart", "date-utils"], "{said}");
    }
}
