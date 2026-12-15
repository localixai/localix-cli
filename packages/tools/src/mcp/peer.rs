//! One connection to a server, whichever transport carries it (a child's stdio, or Streamable
//! HTTP): its handshake, requests within a deadline, and a request given up cancelled as the
//! specification says.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use contracts::web::Web;
use serde_json::Value;

use super::config::Server;
use super::failure::Failure;
use super::http::Session;
use super::process::Pipe;
use super::spec::{self, Ask};
use crate::shell::Scope;
use crate::workspace::Workspace;

const CHECK_STOP: Duration = Duration::from_millis(25);
pub(super) const STOPPED: &str = "MCP request cancelled";
pub(super) const LATE: &str = "MCP server did not answer in time";
pub(super) const PING: Duration = Duration::from_secs(2);
pub(super) const GRACE: Duration = Duration::from_secs(2);

/// What reaches a peer from its transport.
pub(super) enum In {
    /// A message for a request of ours.
    Message(Value),
    /// The connection broke, and why.
    Broken(&'static str),
    /// The request `id` came to nothing, and why (an HTTP exchange of its own that failed).
    Lost(u64, &'static str),
}

/// The transport a peer's messages go out on: a child's stdio, read on one channel for every
/// answer, or an HTTP session, with a way back of its own for each request.
enum Link {
    Stdio { pipe: Pipe, receive: Receiver<In> },
    Http(Session),
}

pub(super) struct Peer {
    link: Link,
    next: u64,
    pub(super) tools: bool,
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
        let (inbound, receive) = sync_channel(4);
        let pipe = Pipe::start(server, workspace, hidden, scope, inbound)?;
        Self::open(Link::Stdio { pipe, receive }, deadline, stopped)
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
            next: 0,
            tools: false,
        };
        // Never cancelled, as the specification asks: a start given up ends the server instead.
        let initialize = peer.send(Ask::Initialize, deadline)?;
        let init = peer.wait(initialize, deadline, stopped)?;
        let incompatible = Failure::Broken("incompatible MCP server initialization");
        peer.tools = spec::handshake(&init).ok_or(incompatible)?;
        let initialized = spec::initialized()?;
        match &mut peer.link {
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
        &mut self,
        ask: Ask,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Value, Failure> {
        // Asked to stop while the gate asked the person, or already late: nothing is sent.
        on_time(deadline, stopped)?;
        let id = self.send(ask, deadline)?;
        let why = match self.wait(id, deadline, stopped) {
            Err(Failure::Abandoned(why)) => why,
            answer @ (Ok(_)
            | Err(Failure::Rejected(_) | Failure::Broken(_) | Failure::Refused(_))) => {
                return answer;
            }
        };
        // Over HTTP, its exchange stops, and the cancellation goes once the request reached the
        // server, never ahead of it.
        let cancelled = spec::cancelled(id, why)?;
        if let Link::Http(session) = &mut self.link {
            session.cancel(id, cancelled)?;
        } else {
            self.notify(cancelled, Instant::now() + GRACE)?;
        }
        if why != LATE {
            return Err(Failure::Abandoned(why));
        }
        // Any answer, an error too, shows the server still reads and writes.
        let ping = self.send(Ask::Ping, Instant::now() + PING)?;
        match self.wait(ping, Instant::now() + PING, stopped) {
            Ok(_) | Err(Failure::Rejected(_) | Failure::Abandoned(STOPPED)) => {
                Err(Failure::Abandoned(why))
            }
            Err(Failure::Abandoned(_) | Failure::Broken(_) | Failure::Refused(_)) => {
                Err(Failure::Broken(LATE))
            }
        }
    }

    fn send(&mut self, ask: Ask, deadline: Instant) -> Result<u64, Failure> {
        self.next += 1;
        let id = self.next;
        let opening = matches!(ask, Ask::Initialize);
        let frame = spec::request(ask, id)?;
        match &mut self.link {
            Link::Stdio { pipe, .. } => pipe.write(frame)?,
            Link::Http(session) => session.request(frame, id, opening, deadline)?,
        }
        Ok(id)
    }

    /// The answer to request `id`; the transport has answered the server's own requests.
    fn wait(
        &mut self,
        id: u64,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Value, Failure> {
        match &mut self.link {
            Link::Stdio { receive, .. } => {
                wait_on(receive, id, deadline, stopped, "MCP server closed stdout")
            }
            Link::Http(session) => session.wait(id, deadline, stopped),
        }
    }

    /// The id of its session, an HTTP server's that gave one.
    pub(super) fn session(&self) -> Option<String> {
        match &self.link {
            Link::Stdio { .. } => None,
            Link::Http(session) => session.id(),
        }
    }

    /// A notification sent, which nothing answers.
    pub(super) fn notify(&mut self, frame: Vec<u8>, deadline: Instant) -> Result<(), Failure> {
        match &mut self.link {
            Link::Stdio { pipe, .. } => pipe.write(frame),
            Link::Http(session) => session.notify(frame, deadline),
        }
    }
}

impl Drop for Peer {
    /// Each transport's own end: stdio's input closed, then signals, each with a bounded wait;
    /// HTTP's session deleted and its exchanges joined.
    fn drop(&mut self) {
        match &mut self.link {
            Link::Stdio { pipe, receive } => pipe.end(receive),
            Link::Http(session) => session.end(),
        }
    }
}

/// The answer to request `id` from `receive`, waited for until `deadline` or a stop; `closed`
/// says why there is none when the way back closed.
pub(super) fn wait_on(
    receive: &Receiver<In>,
    id: u64,
    deadline: Instant,
    stopped: &dyn Fn() -> bool,
    closed: &'static str,
) -> Result<Value, Failure> {
    loop {
        on_time(deadline, stopped)?;
        let left = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(left.min(CHECK_STOP)) {
            Ok(In::Message(mut message)) if message["id"] == id => {
                return spec::answer(&mut message);
            }
            Ok(In::Broken(why)) => return Err(Failure::Broken(why)),
            // A request lost as its time ran out ran out of time, as any other.
            Ok(In::Lost(lost, why)) if lost == id => {
                on_time(deadline, stopped)?;
                return Err(Failure::Broken(why));
            }
            Ok(In::Message(_) | In::Lost(..)) | Err(RecvTimeoutError::Timeout) => {}
            // A way back that closed at the deadline is a request out of time, as any other.
            Err(RecvTimeoutError::Disconnected) => {
                on_time(deadline, stopped)?;
                return Err(Failure::Broken(closed));
            }
        }
    }
}

/// Whether there is still time, and no stop: nothing goes out otherwise.
fn on_time(deadline: Instant, stopped: &dyn Fn() -> bool) -> Result<(), Failure> {
    if stopped() {
        return Err(Failure::Abandoned(STOPPED));
    }
    if Instant::now() >= deadline {
        return Err(Failure::Abandoned(LATE));
    }
    Ok(())
}
