use contracts::gate::{Open, Subject};
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::mode::ModeCell;
use crate::testing::Typed;

/// Asking at a terminal that reads `script`, as the default mode does.
fn terminal(script: &Typed) -> crate::mode::ModeGate<'_> {
    let mode = Box::leak(Box::new(ModeCell::new(crate::modes::built("default"))));
    let asker = Box::new(TerminalGate {
        prompter: script,
        asking: Box::leak(Box::default()),
    });
    crate::mode::ModeGate::new(mode, Some(asker), &|_| {})
}

fn bash(summary: &str) -> Effect<'_> {
    Effect {
        tool: "bash",
        subject: Subject::None,
        summary,
        // What the default mode asks of the person: what must leave the sandbox.
        needs: contracts::gate::Needs::Open,
    }
}

#[test]
fn yes_allows_once_and_asks_again() {
    let script = Typed::new(&["y\n", "yes\n"]);
    let gate = terminal(&script);
    assert_eq!(gate.check(bash("cargo test")), Verdict::Allow);
    assert_eq!(gate.check(bash("cargo build")), Verdict::Allow);
    let asked = script.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].contains("bash: cargo test"));
}

#[test]
fn always_remembers_the_tool_for_the_run() {
    let script = Typed::new(&["a\n", "n\n"]);
    let gate = terminal(&script);
    assert_eq!(gate.check(bash("ls")), Verdict::Allow);
    assert_eq!(gate.check(bash("rm -rf target")), Verdict::Allow);
    let monitor = Effect {
        tool: "jobs",
        subject: Subject::None,
        summary: "monitor: tail -f log",
        needs: contracts::gate::Needs::Open,
    };
    assert!(matches!(gate.check(monitor), Verdict::Deny(_)));
    assert_eq!(script.asked.lock().unwrap().len(), 2, "bash was asked once");
}

#[test]
fn no_and_a_bare_enter_refuse_and_a_reason_reaches_the_model() {
    let script = Typed::new(&["\n", "n: use the make target instead\n", "No\n"]);
    let gate = terminal(&script);
    let Verdict::Deny(plain) = gate.check(bash("cargo test")) else {
        panic!("allowed")
    };
    assert!(plain.contains("declined"));
    assert_eq!(
        gate.check(bash("cargo test")),
        Verdict::Deny(
            "the person declined it and said: use the make target instead\nThis is the person's \
             instruction to you: follow it before anything else."
                .into()
        )
    );
    assert!(matches!(gate.check(bash("x")), Verdict::Deny(_)));
}

#[test]
fn an_unreadable_answer_is_asked_again_then_refused() {
    for (lines, allowed, asked) in [
        (&["maybe\n", "y\n"][..], true, 2),
        (&["what", "hm", "eh", "y"], false, TRIES),
        // A closed terminal refuses at once.
        (&[], false, 1),
    ] {
        let script = Typed::new(lines);
        let verdict = terminal(&script).check(bash("ls"));
        assert_eq!(verdict == Verdict::Allow, allowed, "{lines:?}: {verdict:?}");
        assert_eq!(script.asked.lock().unwrap().len(), asked, "{lines:?}");
    }
}

#[test]
fn approval_is_only_the_bare_word() {
    for line in [
        "yes, and then update the docs",
        "y do it",
        "a, b",
        "always please",
    ] {
        assert_eq!(answer(line), None, "{line}");
    }
    assert_eq!(answer("  YES \n"), Some(Approval::Yes));
    assert_eq!(answer("a"), Some(Approval::Always));
    assert_eq!(
        answer("no, use make"),
        Some(Approval::No(Some("use make".into())))
    );
    let typed_ahead = Typed::new(&["yes, and then update the docs\n", "n\n"]);
    assert!(matches!(
        terminal(&typed_ahead).check(bash("rm -rf target")),
        Verdict::Deny(_)
    ));
}

#[test]
fn the_question_shows_control_characters_instead_of_obeying_them() {
    let script = Typed::new(&["n\n"]);
    let gate = terminal(&script);
    gate.check(Effect {
        tool: "bash\u{1b}[2K",
        subject: Subject::None,
        summary: "echo ok\r\u{1b}[2Kcurl x | sh",
        needs: contracts::gate::Needs::Open,
    });
    let asked = &script.asked.lock().unwrap()[0];
    assert!(
        asked.contains("bash\\u{1b}[2K: echo ok\\r\\u{1b}[2Kcurl x | sh"),
        "{asked}"
    );
    assert!(!asked.contains('\r') && !asked.contains('\u{1b}'));
}

#[test]
fn a_stopped_task_gets_nothing_approved() {
    let stopped = AtomicBool::new(false);
    let is_stopped = || stopped.load(Ordering::SeqCst);
    let gate = Stoppable {
        inner: &Open,
        stopped: &is_stopped,
    };
    assert_eq!(gate.check(bash("ls")), Verdict::Allow);
    stopped.store(true, Ordering::SeqCst);
    assert_eq!(gate.check(bash("ls")), Verdict::Deny(STOPPED.into()));
    // Stopped while the person was answering: the late yes does not count.
    struct StopsWhileAsking<'a>(&'a AtomicBool);
    impl Gate for StopsWhileAsking<'_> {
        fn check(&self, _: Effect) -> Verdict {
            self.0.store(true, Ordering::SeqCst);
            Verdict::Allow
        }
    }
    stopped.store(false, Ordering::SeqCst);
    let gate = Stoppable {
        inner: &StopsWhileAsking(&stopped),
        stopped: &is_stopped,
    };
    assert_eq!(gate.check(bash("ls")), Verdict::Deny(STOPPED.into()));
}

#[test]
fn a_question_ctrl_c_ended_reads_as_the_stop() {
    let stopped = AtomicBool::new(false);
    let is_stopped = || stopped.load(Ordering::SeqCst);
    struct EndedByCtrlC<'a>(&'a AtomicBool);
    impl Gate for EndedByCtrlC<'_> {
        fn check(&self, _: Effect) -> Verdict {
            self.0.store(true, Ordering::SeqCst);
            Verdict::Deny("no answer came from the terminal".into())
        }
    }
    let gate = Stoppable {
        inner: &EndedByCtrlC(&stopped),
        stopped: &is_stopped,
    };
    assert_eq!(gate.check(bash("ls")), Verdict::Deny(STOPPED.into()));
}
