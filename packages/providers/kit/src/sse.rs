//! Server-sent events, read from a whole streamed body, or as its pieces arrive ([`Feed`]): each
//! event's `data`, parsed as JSON.

use serde_json::Value;

/// The JSON `data` of each event in `body`, in order, read as the caller goes: a long stream's
/// thousands of events are never held at once. Multi-line data is joined, comments and `[DONE]`
/// are skipped, and data that is not JSON is left out.
pub fn events(body: &str) -> impl Iterator<Item = Value> + '_ {
    let mut lines = body.lines();
    let mut data = String::new();
    std::iter::from_fn(move || {
        loop {
            let line = lines
                .next()
                .map(|line| line.strip_suffix('\r').unwrap_or(line));
            match line {
                // An event ends at a blank line, the last at the body's end. `[DONE]` and
                // anything else that is not JSON fail to parse and are left out.
                Some("") | None => {
                    let event = serde_json::from_str(&data).ok();
                    data.clear();
                    if event.is_some() || line.is_none() {
                        return event;
                    }
                }
                Some(line) => {
                    if let Some(value) = line.strip_prefix("data:") {
                        if !data.is_empty() {
                            data.push('\n');
                        }
                        data.push_str(value.strip_prefix(' ').unwrap_or(value));
                    }
                }
            }
        }
    })
}

/// Events read as a body's pieces arrive: a piece may end anywhere, inside a line or a character,
/// and what it leaves open waits for the next.
#[derive(Default)]
pub struct Feed {
    /// The line begun and not yet ended.
    line: Vec<u8>,
    /// The data of the event begun.
    data: String,
}

impl Feed {
    /// `piece` read on from where the last ended; each event it ends handed to `each`, its data
    /// read as [`events`] reads it.
    pub fn push(&mut self, piece: &[u8], mut each: impl FnMut(Value)) {
        let mut rest = piece;
        while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
            let (line, after) = rest.split_at(end);
            self.line.extend_from_slice(line);
            rest = after.get(1..).unwrap_or_default();
            let line = std::mem::take(&mut self.line);
            // A line ends at a newline byte, which no character holds a part of: it is whole.
            let line = String::from_utf8_lossy(&line);
            let line = line.strip_suffix('\r').unwrap_or(&line);
            if line.is_empty() {
                if let Ok(event) = serde_json::from_str(&self.data) {
                    each(event);
                }
                self.data.clear();
            } else if let Some(value) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(value.strip_prefix(' ').unwrap_or(value));
            }
        }
        self.line.extend_from_slice(rest);
    }
}

#[cfg(test)]
#[path = "sse_tests.rs"]
mod tests;
