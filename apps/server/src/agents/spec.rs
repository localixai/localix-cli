//! What the model reads of `agents`: its description, its schema, and what it is told once its
//! work has begun.

use serde_json::{Value, json};

pub(crate) const NAME: &str = "agents";

/// Said once in each goal's work, after its first calls (K9). A model that reads it only with the
/// tools writes the pieces one after another all the same: it split 3 runs of 12 so. Asked here how
/// many they are, it split at 24 of 24 such moments, and at none of 36 with one piece or steps in
/// order (DeepSeek V4.1 Flash, 2026-12-25).
pub(super) const ASIDE: &str = "A note from llx, not from the user. Before you write anything: how \
many pieces is the work that need nothing of each other's text (a module each, a failing test \
file each, a page each)? One, or steps that build on each other: do it yourself. Two or more: \
write none of them yourself and do not think them through, but call `agents` `split` now, with \
one part for each piece; only a guide they all need and you have not read, read first. Copies of \
you, which have read all this, then write them all at the same time, in the time of the longest \
one.";

/// What the model reads of `split`, where the person has not turned it off.
const SPLIT: &str = "Do pieces of the work at the same time (`split`), or start other agents and \
work with them.
When what is to be written or mended comes to two or more pieces that need nothing of each \
other's text (modules, failing test files, pages), call `split`, with one part for each piece, \
the moment you know what the pieces are: before you read what only one of them needs, or think \
any of them through. Each is done by a copy of you that knows this whole conversation, all at \
the same time, so together they take as long as the longest. A copy begins with the text of its \
`files` and with what its `check` says, and is done once that check passes. The call returns \
once every part is done, with what each did and what `then`, the check of the whole, says: with \
that good, answer. One piece alone, or steps that build on each other, you do yourself.";

/// What it reads of the agents it starts and goes on with.
const START: &str = "Start other agents (`spawn`) only when the person or the project's \
instructions ask for agents, delegation or parallel work; a request for depth or a careful look \
is not such an ask. Never hand an agent the work your next step waits on, what you are reading \
or doing yourself, or one part to two agents: it is paid for twice, and you wait for it either \
way. An agent is a session of its own with the same tools (but this \
one, `ask` and `jobs`), workspace and approvals. By default it is a fork: it starts with this \
whole conversation, so its task can be short: the part that is its own, the constraints, and \
what its answer must contain. With `context: \"fresh\"` it starts knowing nothing: give it a \
complete task. Agents work in the background, at the same time: start every independent one in \
the same reply, then do your own part, which overlaps none of theirs. An agent's answer comes \
to you by itself, as an `<agent_result>` message; your task does not end before the agents you \
started have answered. It is the agent's own account: check what matters before you rely on \
it, and say in your answer what agents did.";

const SPLIT_ACTION: &str = "- `split` with `task` (what every part is to do), `parts` (each a \
`name`, its `files`, its `check`, and a `task` of its own only where it needs one) and `then`: \
do them all at the same time.";

const ACTIONS: &str =
    "- `spawn` with `task` (a short `name`, and `context`): start an agent; returns at once.
- `send` with `agent` and `message`: tell an agent more. One that is working reads it at its \
next step; one that is done goes on with it.
- `wait`, with `agents` (all working ones when left out) and `timeout_ms`: wait until one of \
them answers, and get the answers that came.
- `list`: the agents of this session, and what each is doing.
- `close` with `agent`: stop an agent and end it.";

/// What the model reads of the tool; `splits`: it may split the work of its own accord.
pub(super) fn description(splits: Splits) -> String {
    match splits {
        Splits::Yes => format!("{SPLIT}\n{START}\nActions:\n{SPLIT_ACTION}\n{ACTIONS}"),
        Splits::No => format!("{START}\nActions:\n{ACTIONS}"),
    }
}

/// Whether the model may split its work of its own accord: it is quicker, and costs more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Splits {
    Yes,
    No,
}

impl Splits {
    /// As `setting` has it, the value of `split` in the person's settings: `false` alone says no.
    pub(crate) fn chosen(setting: Option<&Value>) -> Self {
        match setting {
            Some(Value::Bool(false)) => Self::No,
            Some(_) | None => Self::Yes,
        }
    }
}

/// A string argument, and what it is for.
pub(crate) fn text(what: &str) -> Value {
    json!({"type": "string", "description": what})
}

pub(super) fn parameters(splits: Splits) -> Value {
    let mut schema = json!({
        "type": "object",
        "required": ["action"],
        "additionalProperties": false,
        "properties": {
            "action": {
                "type": "string",
                "enum": ["split", "spawn", "send", "wait", "list", "close"],
            },
            "task": text(match splits {
                Splits::Yes => {
                    "split: what every part is to do. spawn: what the agent is to do; a fork \
                     knows this conversation, a fresh agent knows nothing else, so give it \
                     everything."
                }
                Splits::No => {
                    "spawn: what the agent is to do. A fork knows this conversation; a fresh \
                     agent knows nothing else, so give it everything."
                }
            }),
            "parts": {
                "type": "array",
                "items": part_parameters(),
                "description": "split: one part for each piece, two or more: a piece joined to \
                    another waits for it.",
            },
            "then": text(
                "split: the shell command that checks the whole, run once every part is done: \
                 what it prints comes back with what they did."
            ),
            "context": {
                "type": "string",
                "enum": ["fork", "fresh"],
                "description": "spawn: `fork` (the default): it starts with this conversation; \
                    `fresh`: with nothing but its task.",
            },
            "name": text(
                "spawn: a short name for the agent, one or two words (`tests`, `api-scout`)."
            ),
            "agent": text("send, close: the agent's name, or its session id."),
            "message": text("send: what to tell the agent next."),
            "agents": {
                "type": "array",
                "items": {"type": "string"},
                "description": "wait: the agents to wait for; every working one when left out.",
            },
            "timeout_ms": {
                "type": "integer",
                "description": "wait: how long to wait at most, in milliseconds (30000 by \
                    default, at most 600000).",
            },
        },
    });
    if splits == Splits::No {
        let properties = &mut schema["properties"];
        properties["action"]["enum"] = json!(["spawn", "send", "wait", "list", "close"]);
        for of_split in ["parts", "then"] {
            properties.as_object_mut().map(|all| all.remove(of_split));
        }
    }
    schema
}

/// A part of a split, as the model gives it.
fn part_parameters() -> Value {
    json!({
        "type": "object",
        "required": ["name", "files", "check"],
        "additionalProperties": false,
        "properties": {
            "name": text("A short name, one or two words (`cart`, `parser`)."),
            "files": {
                "type": "array",
                "items": {"type": "string"},
                "description": "What it has to see whole: the files it changes, and where it \
                    writes them anew, their own test. For a fault, what its check prints is \
                    enough. No guide they all need: read that yourself before you split.",
            },
            "check": text(
                "The project's own quick command that fails now and passes once this part alone \
                 is done: its test file's, say. Never the whole suite's, nor a script of yours: \
                 \"\" where the project has none. It is run for the part after each of its \
                 changes; once it passes, the part is done."
            ),
            "task": text("What to do there, where the `task` of all does not say it."),
        },
    })
}
