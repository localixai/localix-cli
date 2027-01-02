//! The connection's wire: one JSON-RPC message a line each way, within a bound, the server's own
//! requests answered as they come.

use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{SyncSender, TrySendError};

use serde::Serialize;
use serde_json::Value;

use crate::mcp::failure::Failure;
use crate::mcp::spec;

/// The longest message either way, a line here and an HTTP body or event alike: a bound on what is
/// held, as what a server gives is a program's to read and the model reads what that prints.
pub(in crate::mcp) const MAX_FRAME: usize = 8 << 20;

/// What the writer is handed: a line to write, or the end of the server's input.
pub(in crate::mcp) enum Out {
    Frame(Vec<u8>),
    End,
}

/// `message` as one line of the wire, written straight from its type.
pub(in crate::mcp) fn frame(message: &impl Serialize) -> Result<Vec<u8>, Failure> {
    let invalid = |_private| Failure::Broken("invalid MCP request");
    let mut data = serde_json::to_vec(message).map_err(invalid)?;
    if data.len() >= MAX_FRAME {
        return Err(Failure::Broken("MCP request is too large"));
    }
    data.push(b'\n');
    Ok(data)
}

/// The server's frames: its own requests answered here at once, whether a request of ours waits
/// or not (a ping between calls), its answers handed to `give`. It stops, saying why, at the first
/// frame that is not one line of JSON-RPC 2.0 within the bound.
pub(in crate::mcp) fn read(
    stdout: impl Read,
    give: &mut dyn FnMut(Value),
    back: &SyncSender<Out>,
) -> &'static str {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut bounded = reader.by_ref().take(MAX_FRAME as u64);
        if bounded.read_until(b'\n', &mut line).is_err() || line.last() != Some(&b'\n') {
            return match line.len() < MAX_FRAME {
                true => "MCP server closed stdout",
                false => "MCP server sent more than 8 MB at once",
            };
        }
        let text = std::str::from_utf8(&line).unwrap_or_default();
        let message = serde_json::from_str::<Value>(text).unwrap_or_default();
        if message["jsonrpc"] != "2.0" {
            return "MCP server wrote on its stdout what is no MCP message";
        }
        match (message.get("method"), message.get("id")) {
            (Some(method), Some(id)) => {
                let Some(data) = spec::reply(method, id) else {
                    continue;
                };
                // A server that asks faster than it reads the answers breaks the connection, as
                // one that reads none of our requests does; a writer gone is the peer ending.
                if let Err(TrySendError::Full(_)) = back.try_send(Out::Frame(data)) {
                    return "MCP server is not reading its answers";
                }
            }
            // A notification: none is used yet.
            (Some(_), None) => {}
            (None, _) => give(message),
        }
    }
}
