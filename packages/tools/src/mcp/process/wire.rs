//! The connection's wire: one JSON-RPC message a line each way, within a bound, the server's own
//! requests answered as they come.

use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{SyncSender, TrySendError};

use serde::Serialize;
use serde_json::Value;

use crate::mcp::failure::Failure;
use crate::mcp::peer::In;
use crate::mcp::spec;

/// The longest message either way, a line here and an HTTP body or event alike.
pub(in crate::mcp) const MAX_FRAME: usize = 1024 * 1024;

/// What the writer is handed: a line to write, or the end of the server's input.
pub(super) enum Out {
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
/// or not (a ping between calls), the rest handed on to `to`. It stops at the first frame that is
/// not one line of JSON-RPC 2.0 within the bound.
pub(super) fn read(stdout: impl Read, to: &SyncSender<In>, back: &SyncSender<Out>) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .by_ref()
            .take(MAX_FRAME as u64)
            .read_until(b'\n', &mut line)
            .is_err()
            || line.last() != Some(&b'\n')
        {
            break;
        }
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            break;
        };
        if message["jsonrpc"] != "2.0" {
            break;
        }
        match (message.get("method"), message.get("id")) {
            (Some(method), Some(id)) => {
                let Some(data) = spec::reply(method, id) else {
                    continue;
                };
                // A server that asks faster than it reads the answers breaks the connection, as
                // one that reads none of our requests does; a writer gone is the peer ending.
                if let Err(TrySendError::Full(_)) = back.try_send(Out::Frame(data)) {
                    let _ = to.send(In::Broken("MCP server is not reading its answers"));
                    break;
                }
            }
            // A notification: none is used yet, so none may fill the queue and stop this reader.
            (Some(_), None) => {}
            (None, _) => {
                if to.send(In::Message(message)).is_err() {
                    break;
                }
            }
        }
    }
}
