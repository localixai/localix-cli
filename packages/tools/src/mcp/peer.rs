//! One connection to a server, whichever transport carries it (a child's stdio, or Streamable
//! HTTP): its handshake, any number of requests at once, each within its deadline and with a way
//! back of its own, and a request given up cancelled as the specification says.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use contracts::web::Web;
use serde_json::{Value, json};

use super::config::Server;
use super::failure::Failure;
use super::http::Session;
use super::process::{self, Pipe, read};
use super::spec::{self, Ask};
use crate::shell::Scope;
use crate::workspace::Workspace;

pub(super) const CHECK_STOP: Duration = Duration::from_millis(25);
pub(super) const STOPPED: &str = "MCP request cancelled";
pub(super) const LATE: &str = "MCP server did not answer in time";
pub(super) const BUSY: &str = "it is asked too often: make fewer calls at once";
pub(super) const PING: Duration = Duration::from_secs(2);
pub(super) const GRACE: Duration = Duration::from_secs(2);
/// The messages that wait for a stdio server to read them: the requests a program makes at once, and
/// a burst of answers to the server's own.
const ROOM: usize = 64;

/// What comes back for a request.
pub(super) enum In {
    /// The server's answer to it.
    Answer(Value),
    /// It came to nothing, and why: the connection broke, or its own exchange failed.
    Lost(&'static str),
}

/// The transport a peer's messages go out on: a child's stdio, where one reader hands each answer
/// to its request, or an HTTP session, where each request is an exchange of its own.
enum Link {
    Stdio { pipe: Pipe, answers: Arc<Answers> },
    Http(Session),
}

pub(super) struct Peer {
    link: Link,
    next: AtomicU64,
    pub(super) tools: bool,
}

/// The ways back of the requests a stdio server owes an answer, by their ids.
struct Answers {
    owed: Mutex<Owed>,
    /// When it last gave one: a server that answers one request at a time is not late with the last
    /// of many while it goes on answering the others.
    heard: Mutex<Instant>,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            owed: Mutex::default(),
            heard: Mutex::new(Instant::now()),
        }
    }
}

enum Owed {
    To(BTreeMap<u64, SyncSender<In>>),
    /// The server's output ended, and why: it answers nothing more.
    Nothing(&'static str),
}

impl Default for Owed {
    fn default() -> Self {
        Self::To(BTreeMap::new())
    }
}

impl Answers {
    /// The way back of request `id`, made before it is sent.
    fn expect(&self, id: u64) -> Receiver<In> {
        // Room for the one answer a request has.
        let (answer, back) = sync_channel(1);
        match &mut *crate::lock(&self.owed) {
            Owed::To(waiting) => {
                waiting.insert(id, answer);
            }
            Owed::Nothing(why) => {
                let _ = answer.try_send(In::Lost(why));
            }
        }
        back
    }

    /// `message` handed to the request it answers; one nobody waits for (given up, or never made)
    /// is passed over.
    fn give(&self, message: Value) {
        let to = match &mut *crate::lock(&self.owed) {
            Owed::To(waiting) => message["id"].as_u64().and_then(|id| waiting.remove(&id)),
            Owed::Nothing(_) => None,
        };
        if let Some(answer) = to {
            *crate::lock(&self.heard) = Instant::now();
            let _ = answer.try_send(In::Answer(message));
        }
    }

    /// Request `id` is given up.
    fn forget(&self, id: u64) {
        if let Owed::To(waiting) = &mut *crate::lock(&self.owed) {
            waiting.remove(&id);
        }
    }

    /// The server answers nothing more: every request that waits is told `why`.
    fn end(&self, why: &'static str) {
        let was = std::mem::replace(&mut *crate::lock(&self.owed), Owed::Nothing(why));
        if let Owed::To(waiting) = was {
            for answer in waiting.into_values() {
                let _ = answer.try_send(In::Lost(why));
            }
        }
    }
}

impl Peer {
    /// A stdio server started in `scope`, and its handshake made by `deadline`.
    pub(super) fn stdio(
        server: &Server,
        workspace: &Workspace,
        hidden: &[String],
        scope: Scope,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, Failure> {
        // An old peer may have taken seconds to end since the caller looked: nothing launches
        // once the person stopped or the time is up.
        on_time(deadline, stopped)?;
        let answers = Arc::new(Answers::default());
        let to = Arc::clone(&answers);
        let launched = process::launched(server, workspace, hidden, scope)?;
        let pipe = Pipe::start(launched, ROOM, move |stdout, back| {
            to.end(read(stdout, &mut |message| to.give(message), back));
        })?;
        Self::open(Link::Stdio { pipe, answers }, deadline, stopped)
    }

    /// An HTTP server's session, its handshake made by `deadline`.
    pub(super) fn http(
        server: &Server,
        web: &Arc<dyn Web>,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, Failure> {
        on_time(deadline, stopped)?;
        let session = Session::new(server, Arc::clone(web))?;
        Self::open(Link::Http(session), deadline, stopped)
    }

    fn open(link: Link, deadline: Instant, stopped: &dyn Fn() -> bool) -> Result<Self, Failure> {
        let mut peer = Self {
            link,
            next: AtomicU64::new(1),
            tools: false,
        };
        // Never cancelled, as the specification asks: a start given up ends the server instead.
        let (_, back) = peer.send(Ask::Initialize, deadline)?;
        let init = answer(&back, &|| deadline, stopped)?;
        let incompatible = Failure::Broken("incompatible MCP server initialization");
        peer.tools = spec::handshake(&init).ok_or(incompatible)?;
        let initialized = spec::initialized()?;
        match &peer.link {
            Link::Stdio { pipe, .. } => pipe.write(initialized)?,
            // Each message its own exchange: no request may overtake the end of the handshake.
            Link::Http(session) => {
                session.agree(init["protocolVersion"].as_str().unwrap_or_default());
                session.deliver(initialized, Instant::now() + GRACE)?;
            }
        }
        Ok(peer)
    }

    /// `ask`'s result, waited for until `deadline` or a stop. A request given up is cancelled
    /// as the specification says: the server is told, and an answer arriving later is passed over
    /// as any other id is. One that ran out of time is followed by a ping: a server that answers
    /// it was slow and stays, one that does not is stuck.
    pub(super) fn request(
        &self,
        ask: Ask,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Value, Failure> {
        // Asked to stop while the gate asked the person, or already late: nothing is sent.
        on_time(deadline, stopped)?;
        let wait = deadline.saturating_duration_since(Instant::now());
        let (id, back) = self.send(ask, deadline)?;
        let until = || match &self.link {
            Link::Stdio { answers, .. } => deadline.max(*crate::lock(&answers.heard) + wait),
            Link::Http(_) => deadline,
        };
        let why = match answer(&back, &until, stopped) {
            Err(Failure::Abandoned(why)) => why,
            answer @ (Ok(_)
            | Err(Failure::Rejected(_) | Failure::Broken(_) | Failure::Refused(_))) => {
                return answer;
            }
        };
        // Over HTTP, its exchange stops, and the cancellation goes once the request reached the
        // server, never ahead of it.
        let cancelled = spec::cancelled(id, why)?;
        match &self.link {
            Link::Stdio { pipe, answers } => {
                answers.forget(id);
                pipe.write(cancelled)?;
            }
            Link::Http(session) => session.cancel(id, cancelled)?,
        }
        if why != LATE {
            return Err(Failure::Abandoned(why));
        }
        // Any answer, an error too, shows the server still reads and writes.
        let soon = Instant::now() + PING;
        let (_, pong) = self.send(Ask::Ping, soon)?;
        match answer(&pong, &|| soon, stopped) {
            Ok(_) | Err(Failure::Rejected(_) | Failure::Abandoned(STOPPED)) => {
                Err(Failure::Abandoned(why))
            }
            Err(Failure::Abandoned(_) | Failure::Broken(_) | Failure::Refused(_)) => {
                Err(Failure::Broken(LATE))
            }
        }
    }

    /// `ask` sent: its id, and where its answer comes.
    fn send(&self, ask: Ask, deadline: Instant) -> Result<(u64, Receiver<In>), Failure> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let opening = matches!(ask, Ask::Initialize);
        let frame = spec::request(ask, id)?;
        let back = match &self.link {
            Link::Stdio { pipe, answers } => {
                let back = answers.expect(id);
                pipe.write(frame)?;
                back
            }
            Link::Http(session) => session.request(frame, id, opening, deadline)?,
        };
        Ok((id, back))
    }

    /// The id of its session, an HTTP server's that gave one.
    pub(super) fn session(&self) -> Option<String> {
        match &self.link {
            Link::Stdio { .. } => None,
            Link::Http(session) => session.id(),
        }
    }
}

impl Drop for Peer {
    /// Each transport's own end: stdio's input closed, then signals, each with a bounded wait;
    /// HTTP's session deleted and its exchanges joined.
    fn drop(&mut self) {
        match &mut self.link {
            Link::Stdio { pipe, .. } => pipe.end(),
            Link::Http(session) => session.end(),
        }
    }
}

/// The answer that comes on `back`, waited for until what `until` says, or a stop.
fn answer(
    back: &Receiver<In>,
    until: &dyn Fn() -> Instant,
    stopped: &dyn Fn() -> bool,
) -> Result<Value, Failure> {
    loop {
        on_time(until(), stopped)?;
        let left = until().saturating_duration_since(Instant::now());
        let lost = match back.recv_timeout(left.min(CHECK_STOP)) {
            Ok(In::Answer(mut message)) => return spec::answer(&mut message),
            Err(RecvTimeoutError::Timeout) => continue,
            // It took no more than this one request, and stands.
            Ok(In::Lost(BUSY)) => {
                return Err(Failure::Rejected(json!({"code": 429, "message": BUSY})));
            }
            Ok(In::Lost(why)) => why,
            Err(RecvTimeoutError::Disconnected) => "MCP exchange ended without an answer",
        };
        // One lost as its time ran out ran out of time, as any other.
        on_time(until(), stopped)?;
        return Err(Failure::Broken(lost));
    }
}

/// Whether there is still time, and no stop: nothing goes out otherwise.
pub(super) fn on_time(deadline: Instant, stopped: &dyn Fn() -> bool) -> Result<(), Failure> {
    if stopped() {
        return Err(Failure::Abandoned(STOPPED));
    }
    if Instant::now() >= deadline {
        return Err(Failure::Abandoned(LATE));
    }
    Ok(())
}
