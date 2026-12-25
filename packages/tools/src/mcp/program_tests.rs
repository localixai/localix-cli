use super::*;

#[test]
fn the_calls_that_wait_are_made_in_their_order_and_none_once_it_ends() {
    let todo = Todo::default();
    let ask = |id| {
        let what = What::Types(String::new());
        Job::Asked(Ask { id, what }, None)
    };
    let next = |todo: &Todo| match todo.next()? {
        Job::Asked(ask, _) => Some(ask.id),
        Job::Ahead(..) => Some(0),
    };
    {
        let _closing = Closing {
            todo: &todo,
            engine: None,
        };
        let ahead = ahead::Read {
            server: "shop".into(),
            tool: "get_order".into(),
            arguments: serde_json::Map::new(),
        };
        todo.add(Job::Ahead(ahead, Arc::default()));
        (1..=3).for_each(|id| todo.add(ask(id)));
        // What the program waits for comes before what it may ask for.
        assert_eq!(next(&todo), Some(1));
        assert_eq!(next(&todo), Some(2));
    }
    assert!(next(&todo).is_none(), "the third is never made");
}

#[test]
fn a_programs_time_does_not_run_while_the_person_is_asked() {
    let began = Instant::now();
    let after = |seconds: u64| began + Duration::from_secs(seconds);
    let mut time = Time {
        left: Duration::from_secs(10),
        looked: began,
    };
    assert!(!time.out(after(6), false));
    // An hour over a question, and four seconds are left as before.
    assert!(!time.out(after(3606), true));
    assert!(!time.out(after(3609), false));
    assert!(time.out(after(3610), false));
}
