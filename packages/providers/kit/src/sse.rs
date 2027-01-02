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

/// The longest id a stream may name: it goes back as a header (`Last-Event-ID`) when the stream is
/// resumed.
const LONGEST_ID: usize = 8 * 1024;

/// Events read as a body's pieces arrive: a piece may end anywhere, inside a line or a character,
/// and what it leaves open waits for the next. Lines end at a CR and LF, an LF or a CR alone, and
/// a byte order mark that opens the stream is skipped. It keeps what the stream says of itself, as
/// the HTML standard reads it: the last event's id and the time to wait before reconnecting. A
/// bounded one holds no line or event's data past its bound: it stops there, and says so.
#[derive(Default)]
pub struct Feed {
    /// The line begun and not yet ended.
    line: Vec<u8>,
    /// Whether the last line ended at a CR: an LF right after it ends no other.
    after_cr: bool,
    /// Whether a line was read: only the first may open with a byte order mark.
    begun: bool,
    /// The data of the event begun.
    data: String,
    /// The id the event begun names, if it names one: it counts once the event ends.
    naming: Option<String>,
    /// The last ended event's id; empty for none.
    id: String,
    /// The reconnection time the stream set, in milliseconds.
    retry: Option<u64>,
    /// The longest line or event's data it holds; none for no bound.
    bound: Option<usize>,
    /// Whether something went past the bound: nothing more is read.
    overflowed: bool,
}

impl Feed {
    /// A feed that holds no line, and no event's data, longer than `bound` bytes.
    #[must_use]
    pub fn bounded(bound: usize) -> Self {
        Self {
            bound: Some(bound),
            ..Self::default()
        }
    }

    /// A feed reading on a stream resumed from the event `last_id`, whose id it keeps until the
    /// stream names another (an empty one clears it).
    #[must_use]
    pub fn resuming(mut self, last_id: &str) -> Self {
        last_id.clone_into(&mut self.id);
        self
    }

    /// Whether a line or an event's data went past the bound, which stopped the feed.
    #[must_use]
    pub const fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// The id of the last event the stream ended, to resume it from (`Last-Event-ID`).
    #[must_use]
    pub fn last_id(&self) -> Option<&str> {
        Some(self.id.as_str()).filter(|id| !id.is_empty())
    }

    /// How long the stream asked a client to wait before it reconnects, in milliseconds.
    #[must_use]
    pub const fn retry(&self) -> Option<u64> {
        self.retry
    }

    /// `piece` read on from where the last ended; each event it ends handed to `each`, its data
    /// read as [`events`] reads it.
    pub fn push(&mut self, piece: &[u8], mut each: impl FnMut(Value)) {
        self.push_text(piece, |text| {
            if let Ok(event) = serde_json::from_str(text) {
                each(event);
            }
        });
    }

    /// `piece` read on as [`Feed::push`] reads it, each event's data handed on as its text, for a
    /// reader that judges it itself; an event with no data is not.
    pub fn push_text(&mut self, piece: &[u8], mut each: impl FnMut(&str)) {
        let mut rest = piece;
        loop {
            // The LF of a CR and LF the last piece ended between ends no line of its own; the
            // next byte, whatever it is, is past it.
            if self.after_cr && !rest.is_empty() {
                self.after_cr = false;
                rest = rest.strip_prefix(b"\n").unwrap_or(rest);
            }
            let Some(end) = rest.iter().position(|&byte| byte == b'\n' || byte == b'\r') else {
                break;
            };
            let (line, after) = rest.split_at(end);
            if self.over(self.line.len() + line.len()) {
                return;
            }
            self.after_cr = after.first() == Some(&b'\r');
            rest = after.get(1..).unwrap_or_default();
            if self.line.is_empty() {
                self.dispatch_line(line, &mut each);
            } else {
                let mut buffered = std::mem::take(&mut self.line);
                buffered.extend_from_slice(line);
                self.dispatch_line(&buffered, &mut each);
                if buffered.capacity() <= 64 * 1024 {
                    buffered.clear();
                    self.line = buffered;
                }
            }
            if self.overflowed {
                return;
            }
        }
        if !self.over(self.line.len() + rest.len()) {
            self.line.extend_from_slice(rest);
        }
    }

    /// Decodes one complete line (stripping any opening UTF-8 BOM on the very first line) and
    /// hands it to [`Self::line_read`].
    fn dispatch_line(&mut self, raw: &[u8], each: &mut impl FnMut(&str)) {
        // A line ends at a CR or LF byte, which no character holds a part of: it is whole.
        let line = String::from_utf8_lossy(raw);
        let first = !std::mem::replace(&mut self.begun, true);
        let line = line
            .strip_prefix('\u{feff}')
            .filter(|_| first)
            .unwrap_or(&line);
        self.line_read(line, each);
    }

    /// One whole line of the stream: a blank one ends the event begun.
    fn line_read(&mut self, line: &str, each: &mut impl FnMut(&str)) {
        if line.is_empty() {
            if let Some(named) = self.naming.take() {
                self.id = named;
            }
            if !self.data.is_empty() {
                each(&self.data);
            }
            self.data.clear();
        } else if let Some(value) = line.strip_prefix("data:") {
            let value = value.strip_prefix(' ').unwrap_or(value);
            if self.over(self.data.len() + 1 + value.len()) {
                return;
            }
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(value);
        } else {
            self.field(line);
        }
    }

    /// Whether holding `size` bytes goes past the bound (or already went): the feed stops.
    fn over(&mut self, size: usize) -> bool {
        self.overflowed |= self.bound.is_some_and(|bound| size > bound);
        self.overflowed
    }

    /// A line of a field other than `data`: an `id` with no NUL in it, a `retry` of digits alone;
    /// a comment or any other field says nothing a reader needs.
    fn field(&mut self, line: &str) {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match name {
            // An id that could not go back as a header stops the feed, as a long line does.
            "id" if value.len() > LONGEST_ID => self.overflowed = true,
            "id" if !value.contains('\0') => self.naming = Some(value.to_owned()),
            "retry" if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => {
                self.retry = value.parse().ok().or(self.retry);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "sse_tests.rs"]
mod tests;
