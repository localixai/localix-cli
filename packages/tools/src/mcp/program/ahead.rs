//! What is called before a program asks for it. A program that goes down a list a server gave it, and
//! awaits a call for each of its items before the next, waits for every one of them in turn. Once two
//! follow each other so, the next are called ahead, as many at once as a program that asked for them
//! together would have, and it finds them answered. What to call is decided here, by what was asked
//! and given alone; the calls are made as any other is (`calls`).
//!
//! Nothing comes of it that a program could tell from its own calls: only tools whose server says that
//! they read and change nothing are called so, with the values the server gave; a question to the
//! person is never brought up by one; and once anything else is done, what came ahead is let go of.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde_json::{Map, Value};

use crate::mcp::peer::CHECK_STOP;

/// The calls ahead of a program at first: each it comes to use makes room for one more, so what is
/// called for nothing, when it ends early, is never much more than what it used. And the most.
const FIRST: usize = 8;
const MOST: usize = 64;
/// The values kept of a session's lists, and the most characters of one: what an id takes.
const VALUES: usize = 20_000;
const LONG: usize = 200;

/// A call of a tool that only reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Read {
    pub(super) server: String,
    pub(super) tool: String,
    pub(super) arguments: Map<String, Value>,
}

/// A list in what a server's tool gives: `path` leads to its values.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Place {
    server: String,
    tool: String,
    path: String,
}

/// Where in a list a value stands: which of the answers it came in, by their calls' order, and where
/// in that one.
type Spot = (u64, usize);

/// Calls of one tool that differ in the argument `name` alone, which takes its values from `place`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Way {
    place: Place,
    name: String,
    /// The call, without that argument.
    rest: Read,
}

/// How far down a list a program came, and whether it goes on to the next each time.
#[derive(Debug, Clone, Copy)]
struct Step {
    at: Spot,
    going: bool,
}

/// What a program's asking for a call comes to.
pub(super) struct Noted {
    /// Its place in the order of the calls.
    pub(super) turn: u64,
    /// The same call, made ahead.
    pub(super) made: Option<Arc<Slot>>,
}

/// The lists a session's servers gave, and how far down them the program running now came.
#[derive(Default)]
pub(in crate::mcp) struct Ahead {
    lists: HashMap<Place, BTreeMap<Spot, Value>>,
    /// Where a server gave a value, by the first time it did.
    spots: HashMap<(String, Value), Vec<(Place, Spot)>>,
    values: usize,
    turn: u64,
    /// Of the program now: what it asked for, and the ways down the lists it took.
    asked: HashSet<Read>,
    steps: HashMap<Way, Step>,
    ways: Vec<Way>,
    /// Called ahead, and not asked for yet.
    waiting: HashMap<Read, Arc<Slot>>,
    used: usize,
    spare: usize,
    over: bool,
}

impl Ahead {
    /// The program asks for `read`; `alone`: with no other call of its own under way.
    pub(super) fn asked(&mut self, read: &Read, alone: bool) -> Noted {
        self.turn += 1;
        let turn = self.turn;
        for (name, value) in &read.arguments {
            let spots = self.spots.get(&(read.server.clone(), value.clone()));
            for (place, at) in spots.cloned().unwrap_or_default() {
                let way = Way {
                    place,
                    name: name.clone(),
                    rest: without(read, name),
                };
                self.stepped(way, at, alone);
            }
        }
        self.asked.insert(read.clone());
        let made = self.waiting.remove(read);
        self.used += usize::from(made.is_some());
        Noted { turn, made }
    }

    /// The program came to `at` by `way`: it goes down the list when it waits for each call and
    /// leaves none out.
    fn stepped(&mut self, way: Way, at: Spot, alone: bool) {
        let going = self.steps.get(&way).is_some_and(|step| {
            let between = (step.at < at).then(|| self.lists.get(&way.place)).flatten();
            let left_out = |(spot, value): (&Spot, &Value)| {
                *spot != step.at && !self.asked.contains(&with(&way, value))
            };
            between.is_some_and(|list| !list.range(step.at..at).any(left_out))
                && (step.going || alone)
        });
        if going && !self.ways.contains(&way) {
            self.ways.push(way.clone());
        }
        self.steps.insert(way, Step { at, going });
    }

    /// `read`, the call of `turn`, gave `data`.
    pub(super) fn gave(&mut self, read: &Read, turn: u64, data: &Value) {
        if self.values > VALUES {
            (self.lists, self.spots, self.values) = Default::default();
        }
        self.keep(read, turn, data, String::new(), false);
    }

    /// The values of `data`'s lists, those a call could take, kept by the path that leads to them.
    fn keep(&mut self, read: &Read, turn: u64, data: &Value, path: String, listed: bool) {
        match data {
            Value::Array(items) => {
                let path = path + "[]";
                for item in items {
                    self.keep(read, turn, item, path.clone(), true);
                }
            }
            Value::Object(fields) => {
                for (name, field) in fields {
                    self.keep(read, turn, field, format!("{path}.{name}"), listed);
                }
            }
            Value::String(text) if text.is_empty() || text.len() > LONG => {}
            Value::String(_) | Value::Number(_) if listed && self.values <= VALUES => {
                let place = Place {
                    server: read.server.clone(),
                    tool: read.tool.clone(),
                    path,
                };
                let spots = self.spots.entry((read.server.clone(), data.clone()));
                let spots = spots.or_default();
                if spots.iter().any(|(known, _)| *known == place) {
                    return;
                }
                let list = self.lists.entry(place.clone()).or_default();
                let last = list.range((turn, 0)..(turn + 1, 0)).next_back();
                let at = (turn, last.map_or(0, |(&(_, at), _)| at + 1));
                list.insert(at, data.clone());
                spots.push((place, at));
                self.values += 1;
            }
            Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => {}
        }
    }

    /// The calls to make ahead now, each with where its answer goes.
    pub(super) fn due(&mut self) -> Vec<(Read, Arc<Slot>)> {
        let mut due = vec![];
        for way in &self.ways {
            let step = self.steps.get(way).filter(|step| step.going && !self.over);
            let Some((step, list)) = step.zip(self.lists.get(&way.place)) else {
                continue;
            };
            for value in list.range(step.at..).map(|(_, value)| value) {
                if self.waiting.len() >= MOST.min(FIRST + self.used) {
                    return due;
                }
                let read = with(way, value);
                if self.asked.contains(&read) || self.waiting.contains_key(&read) {
                    continue;
                }
                self.turn += 1;
                let slot = Arc::new(Slot {
                    turn: self.turn,
                    ..Slot::default()
                });
                self.waiting.insert(read.clone(), Arc::clone(&slot));
                due.push((read, slot));
            }
        }
        due
    }

    /// Nothing more is called ahead of this program; what was is there for it.
    pub(super) fn halt(&mut self) {
        self.over = true;
    }

    /// Something was done that may have changed what a server gives.
    pub(super) fn changed(&mut self) {
        self.over = true;
        self.spare += self.waiting.len();
        self.waiting.clear();
    }

    /// How many calls ahead there are now.
    pub(super) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// The program ended: how many calls were made for nothing. The next begins with the lists alone.
    pub(super) fn end(&mut self) -> usize {
        self.changed();
        let spare = self.spare;
        (self.asked, self.steps, self.ways) = Default::default();
        (self.used, self.spare, self.over) = (0, 0, false);
        spare
    }
}

/// `read` without its argument `name`.
fn without(read: &Read, name: &str) -> Read {
    let mut rest = read.clone();
    rest.arguments.remove(name);
    rest
}

/// The call down `way` with `value`.
fn with(way: &Way, value: &Value) -> Read {
    let mut read = way.rest.clone();
    read.arguments.insert(way.name.clone(), value.clone());
    read
}

/// Where the answer to a call made ahead is waited for.
#[derive(Default)]
pub(super) struct Slot {
    /// The call's place in the order of them all.
    pub(super) turn: u64,
    came: Mutex<Came>,
    change: Condvar,
}

/// A speculative call's answer plus deferred side effects applied only if the program actually
/// consumes it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Prefetched {
    pub(super) data: Value,
    pub(super) raw: Value,
    pub(super) label: String,
    pub(super) added: Vec<String>,
    pub(super) redacted: bool,
}

/// What came of a call made ahead.
#[derive(Default)]
enum Came {
    /// Nobody began it.
    #[default]
    Queued,
    Begun,
    Gave(Prefetched),
    /// Nothing to hand over: the program is to ask for itself.
    Nothing,
}

impl Slot {
    /// Whether the call is to be made now: not where the program came for it first.
    pub(super) fn begin(&self) -> bool {
        let mut came = crate::lock(&self.came);
        let queued = matches!(*came, Came::Queued);
        if queued {
            *came = Came::Begun;
        }
        queued
    }

    pub(super) fn fill(&self, gave: Option<Prefetched>) {
        *crate::lock(&self.came) = gave.map_or(Came::Nothing, Came::Gave);
        self.change.notify_all();
    }

    /// What it gave, waited for until it came or it is `over`. One nobody began is left to who asks:
    /// every thread that could make it might be waiting here.
    pub(super) fn wait(&self, over: &dyn Fn() -> bool) -> Option<Prefetched> {
        let mut came = crate::lock(&self.came);
        while matches!(*came, Came::Begun) && !over() {
            let waited = self.change.wait_timeout(came, CHECK_STOP);
            came = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        match std::mem::replace(&mut *came, Came::Nothing) {
            Came::Gave(data) => Some(data),
            Came::Queued | Came::Begun | Came::Nothing => None,
        }
    }
}

#[cfg(test)]
#[path = "ahead_tests.rs"]
mod tests;
