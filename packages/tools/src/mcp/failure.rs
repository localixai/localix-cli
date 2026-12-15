//! Why a use of a server failed, shaped by what the pool does with the server (P2, LS-ERR-2):
//! keep it, or end it so the next use starts it again.

use std::fmt;

use serde_json::{Value, json};

use super::reply::{Secrets, redact};

#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    /// The server answered with a JSON-RPC error, this object: the model reads it, and the server
    /// stays.
    Rejected(Value),
    /// The use ended with the server sound: the person stopped it, the gate refused it, it ran out
    /// of time and the server was told so and still answers, or the server has no tools. It stays.
    Abandoned(&'static str),
    /// The gate refused the use, with its reason, which the model reads (A1): the server stays.
    Refused(String),
    /// The connection cannot be relied on: the server is ended.
    Broken(&'static str),
}

impl Failure {
    /// What the model and the person read: of an error the server wrote, its code and message
    /// alone, with the values of its environment taken out, as its results are. Its `data` is
    /// left out: it may hold anything, a secret written as a number among it.
    pub(super) fn told(mut self, secrets: &Secrets) -> String {
        match &mut self {
            Self::Rejected(error) => {
                // `get_mut`, not an index: an error that is not an object must not panic here.
                let code = error.get_mut("code").map(Value::take);
                let message = error.get_mut("message").map(Value::take);
                *error = json!({"code":code,"message":message});
                redact(error, secrets);
            }
            // A rule may quote what it matched, a key among it.
            Self::Refused(why) => {
                let mut said = Value::from(std::mem::take(why));
                redact(&mut said, secrets);
                said.as_str().unwrap_or_default().clone_into(why);
            }
            Self::Abandoned(_) | Self::Broken(_) => {}
        }
        self.to_string()
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(error) => write!(f, "MCP server answered with an error: {error}"),
            Self::Abandoned(why) | Self::Broken(why) => f.write_str(why),
            Self::Refused(why) => f.write_str(why),
        }
    }
}
