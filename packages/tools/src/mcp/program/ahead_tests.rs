use super::*;
use serde_json::json;

fn read(tool: &str, arguments: Value) -> Read {
    let Value::Object(arguments) = arguments else {
        panic!("{arguments} is no object");
    };
    Read {
        server: "shop".into(),
        tool: tool.into(),
        arguments,
    }
}

fn orders(customer: &str) -> Read {
    read("list_orders", json!({"customer": customer}))
}

fn order(id: &str) -> Read {
    read("get_order", json!({"id": id}))
}

/// `asked` by a program that waits for it alone, and answered with `gave`.
fn alone(ahead: &mut Ahead, asked: &Read, gave: &Value) -> bool {
    let noted = ahead.asked(asked, true);
    if noted.made.is_none() {
        ahead.gave(asked, noted.turn, gave);
    }
    noted.made.is_some()
}

/// What is to be called ahead now, by the one argument each has.
fn due(ahead: &mut Ahead) -> Vec<String> {
    let due = ahead.due();
    due.into_iter()
        .map(|(read, _)| {
            let argument = read.arguments.values().next().unwrap();
            format!("{} {}", read.tool, argument.as_str().unwrap())
        })
        .collect()
}

fn customers(ids: &[&str]) -> Value {
    let one = |id: &&str| json!({"id": id, "country": "CY", "size": 3});
    json!({"customers": ids.iter().map(one).collect::<Vec<_>>(), "next": null})
}

/// A program that was given `ids` as its customers.
fn given(ids: &[&str]) -> Ahead {
    let mut ahead = Ahead::default();
    let list = read("list_customers", json!({"page": 1}));
    assert!(!alone(&mut ahead, &list, &customers(ids)));
    ahead
}

#[test]
fn two_calls_in_a_row_down_a_list_and_the_next_are_made_ahead() {
    let mut ahead = given(&["c1", "c2", "c3", "c4"]);
    alone(&mut ahead, &orders("c1"), &json!({"orders": []}));
    assert_eq!(due(&mut ahead), [""; 0], "one call is no way down a list");
    let second = ahead.asked(&orders("c2"), true);
    // While the second is still on its way.
    assert_eq!(due(&mut ahead), ["list_orders c3", "list_orders c4"]);
    assert_eq!(due(&mut ahead), [""; 0], "each once");
    ahead.gave(&orders("c2"), second.turn, &json!({"orders": []}));
    assert!(alone(&mut ahead, &orders("c3"), &Value::Null), "made ahead");
    assert!(alone(&mut ahead, &orders("c4"), &Value::Null));
    assert!(
        !alone(&mut ahead, &orders("c4"), &Value::Null),
        "asked again, it is asked anew"
    );
    assert_eq!(ahead.end(), 0);
}

#[test]
fn a_loop_in_a_loop_goes_down_both_lists_and_what_came_ahead_leads_further() {
    let mut ahead = given(&["c1", "c2", "c3"]);
    alone(&mut ahead, &orders("c1"), &json!({"orders": ["o1"]}));
    alone(&mut ahead, &order("o1"), &json!({"status": "paid"}));
    alone(&mut ahead, &orders("c2"), &json!({"orders": ["o2", "o3"]}));
    let made = ahead.due();
    assert_eq!(made.len(), 1, "the customer after it");
    // The next customer's orders come before the program is through with this one's.
    let (third, slot) = &made[0];
    assert_eq!(third, &orders("c3"));
    ahead.gave(third, slot.turn, &json!({"orders": ["o4"]}));
    alone(&mut ahead, &order("o2"), &json!({"status": "open"}));
    assert_eq!(due(&mut ahead), ["get_order o3", "get_order o4"]);
}

#[test]
fn calls_made_together_are_left_alone_and_so_is_a_list_gone_down_with_gaps() {
    let mut ahead = given(&["c1", "c2", "c3", "c4", "c5"]);
    assert!(ahead.asked(&orders("c1"), true).made.is_none());
    for together in ["c2", "c3"] {
        ahead.asked(&orders(together), false);
    }
    assert_eq!(due(&mut ahead), [""; 0]);
    // The next few begin where those ended: a list gone down in handfuls.
    ahead.asked(&orders("c4"), true);
    assert_eq!(due(&mut ahead), ["list_orders c5"]);
    let mut ahead = given(&["c1", "c2", "c3", "c4", "c5", "c6"]);
    for some in ["c1", "c3", "c5"] {
        alone(&mut ahead, &orders(some), &Value::Null);
    }
    assert_eq!(due(&mut ahead), [""; 0]);
}

#[test]
fn few_are_made_ahead_at_first_and_more_as_they_are_used() {
    let ids: Vec<String> = (0..60).map(|at| format!("c{at}")).collect();
    let mut ahead = given(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    alone(&mut ahead, &orders("c0"), &Value::Null);
    alone(&mut ahead, &orders("c1"), &Value::Null);
    assert_eq!(due(&mut ahead).len(), FIRST);
    assert!(alone(&mut ahead, &orders("c2"), &Value::Null));
    assert_eq!(
        due(&mut ahead).len(),
        2,
        "one for the one used, and one more"
    );
    // It ended early: what was made for nothing is counted, never more than a few past those used.
    assert_eq!(ahead.end(), FIRST + 1);
}

#[test]
fn a_long_list_is_never_all_called_ahead() {
    let ids: Vec<String> = (0..900).map(|at| format!("c{at}")).collect();
    let mut ahead = given(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    for id in ids.iter().take(600) {
        alone(&mut ahead, &orders(id), &Value::Null);
        ahead.due();
        assert!(ahead.waiting() <= MOST, "{} at {id}", ahead.waiting());
    }
    assert_eq!(ahead.waiting(), MOST);
}

#[test]
fn once_anything_may_have_changed_nothing_made_ahead_is_given() {
    let mut ahead = given(&["c1", "c2", "c3", "c4"]);
    alone(&mut ahead, &orders("c1"), &Value::Null);
    alone(&mut ahead, &orders("c2"), &Value::Null);
    let made = ahead.due();
    assert_eq!(made.len(), 2);
    ahead.changed();
    // One that was on its way comes back to nobody.
    ahead.gave(&made[0].0, made[0].1.turn, &Value::Null);
    assert!(!alone(&mut ahead, &orders("c3"), &Value::Null));
    assert!(!alone(&mut ahead, &orders("c4"), &Value::Null));
    assert_eq!(due(&mut ahead), [""; 0]);
    assert_eq!(ahead.end(), 2);
}

#[test]
fn a_list_an_earlier_program_was_given_is_gone_down_by_the_next() {
    let mut ahead = given(&["c1", "c2", "c3"]);
    ahead.changed();
    ahead.end();
    alone(&mut ahead, &orders("c1"), &Value::Null);
    alone(&mut ahead, &orders("c2"), &Value::Null);
    assert_eq!(due(&mut ahead), ["list_orders c3"]);
    ahead.halt();
    assert!(
        alone(&mut ahead, &orders("c3"), &Value::Null),
        "what was made stays"
    );
}

#[test]
fn a_page_or_a_word_that_is_in_no_list_leads_nowhere() {
    let mut ahead = Ahead::default();
    for page in 1..5 {
        let asked = read("list_customers", json!({"page": page}));
        alone(
            &mut ahead,
            &asked,
            &json!({"customers": [{"id": format!("c{page}")}], "next": page + 1}),
        );
    }
    // Another server's list is not this one's.
    let other = Read {
        server: "store".into(),
        ..orders("c1")
    };
    alone(&mut ahead, &other, &Value::Null);
    let other = Read {
        server: "store".into(),
        ..orders("c2")
    };
    alone(&mut ahead, &other, &Value::Null);
    assert!(ahead.due().is_empty());
}

#[test]
fn a_call_nobody_began_is_the_programs_to_make_and_one_begun_is_waited_for() {
    // Every thread might wait for one that none of them is free to make.
    let queued = Slot::default();
    assert_eq!(queued.wait(&|| false), None);
    assert!(!queued.begin(), "it is made already");
    let slot = Slot::default();
    assert!(slot.begin());
    std::thread::scope(|scope| {
        let waits = std::thread::Builder::new()
            .name("waits".into())
            .spawn_scoped(scope, || slot.wait(&|| false))
            .unwrap();
        slot.fill(Some(Prefetched {
            data: json!(7),
            raw: json!(7),
            label: String::new(),
            added: vec![],
            redacted: false,
        }));
        assert_eq!(waits.join().unwrap().map(|p| p.data), Some(json!(7)));
    });
    let given_up = Slot::default();
    assert!(given_up.begin());
    assert_eq!(given_up.wait(&|| true), None);
}
