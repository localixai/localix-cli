//! One server of a session, the connection to it and what is known of its tools: a connection is
//! made at the server's first use, in the scope the gate gave that use, and shared by all the uses
//! there are at once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Instant;

use serde_json::Value;

use crate::mcp::config::Server;
use crate::mcp::failure::Failure;
use crate::mcp::known::{self, Known};
use crate::mcp::peer::{CHECK_STOP, Peer, on_time};
use crate::mcp::types::Type;
use crate::shell::Scope;

/// The most characters told of why a server cannot be used.
const WHY: usize = 300;

/// A server, where its connection is, and what is known of its tools.
pub(crate) struct Entry {
    pub(crate) server: Server,
    /// What a program calls it.
    pub(crate) alias: String,
    state: Mutex<State>,
    change: Condvar,
    known: Mutex<Known>,
    /// The file that keeps it, and whether there is news for it.
    kept: Option<PathBuf>,
    news: AtomicBool,
}

enum State {
    /// Not running: it starts at its next use.
    Idle,
    /// Being started, or one running in another scope being ended: a use waits for it.
    Changing,
    /// Running in the scope it was started in, for so many uses.
    Running {
        scope: Scope,
        peer: Arc<Peer>,
        uses: usize,
    },
    /// It did not start ahead of its first use, and why: not tried again (another configuration
    /// makes another entry).
    Failed(String),
}

/// A connection lent for one use: no lock is held while a server starts or is waited on (R6), and
/// one in use is never ended for a use in another scope (R7).
pub(crate) struct Lent<'e> {
    entry: &'e Entry,
    peer: Arc<Peer>,
}

impl Entry {
    /// `server`, called `alias` and not running yet, what is known of it read from the folder
    /// `kept`.
    pub(crate) fn new(server: Server, alias: String, kept: Option<&Path>) -> Self {
        let kept = kept.map(|kept| kept.join(known::file(&server, &alias)));
        Self {
            state: Mutex::new(State::Idle),
            change: Condvar::new(),
            known: Mutex::new(kept.as_deref().map(Known::read).unwrap_or_default()),
            kept,
            news: AtomicBool::new(false),
            alias,
            server,
        }
    }

    /// Whether a lock of it is held now.
    #[cfg(test)]
    pub(crate) fn locked(&self) -> bool {
        self.state.try_lock().is_err()
    }

    /// The connection it has, if it runs, taken from it to be ended.
    pub(crate) fn ending(&self) -> Option<Arc<Peer>> {
        match self.put(State::Idle) {
            State::Running { peer, .. } => Some(peer),
            State::Idle | State::Changing | State::Failed(_) => None,
        }
    }

    /// What a program can call of it, in about `room` characters.
    pub(crate) fn told(&self, room: usize) -> String {
        let alias = &self.alias;
        if let Some(why) = self.failed() {
            let why = known::one_line(&why, WHY);
            return format!("{alias}: it cannot be used in this session: {why}\n");
        }
        let known = crate::lock(&self.known);
        match known.is_empty() {
            true => format!(
                "{alias}: its tools are not known yet, `print(await types(\"{alias}\"))` says them.\n"
            ),
            false => known.told(alias, room),
        }
    }

    pub(crate) fn known<T>(&self, look: impl FnOnce(&Known) -> T) -> T {
        look(&crate::lock(&self.known))
    }

    /// The server listed `tools`.
    pub(crate) fn listed(&self, tools: &Value) {
        if let Value::Array(tools) = tools {
            let news = crate::lock(&self.known).listed(tools);
            self.news.fetch_or(news, Ordering::Relaxed);
        }
    }

    /// `tool` gave `data`.
    pub(crate) fn gave(&self, tool: &str, data: &Value) {
        let gave = Type::of(data);
        let news = crate::lock(&self.known).learn(tool, gave);
        self.news.fetch_or(news, Ordering::Relaxed);
    }

    /// What is known of it kept for the sessions after this one, when there is news. A folder that
    /// cannot be written costs them a turn, and this session nothing.
    pub(crate) fn keep(&self) {
        if let Some(kept) = &self.kept
            && self.news.swap(false, Ordering::Relaxed)
        {
            let known = crate::lock(&self.known).clone();
            let _ = known.keep(kept);
        }
    }

    /// The connection in `scope` for one use, made by `start` when there is none; one in another
    /// scope is ended first, once its own uses are over. Waited for until `deadline` or a stop.
    pub(crate) fn lend(
        &self,
        scope: Scope,
        (deadline, stopped): (Instant, &dyn Fn() -> bool),
        start: impl FnOnce(&Server) -> Result<Peer, Failure>,
    ) -> Result<Lent<'_>, Failure> {
        while !self.claimed(scope) {
            if let Some(peer) = self.taken(scope) {
                return Ok(Lent { entry: self, peer });
            }
            on_time(deadline, stopped)?;
        }
        let mut changing = Changing {
            entry: self,
            next: State::Idle,
        };
        let peer = Arc::new(start(&self.server)?);
        changing.next = State::Running {
            scope,
            peer: Arc::clone(&peer),
            uses: 1,
        };
        Ok(Lent { entry: self, peer })
    }

    /// Whether the caller is to start the server, in `scope`: it does not run, or runs in another
    /// scope with no use left, which is ended here.
    fn claimed(&self, scope: Scope) -> bool {
        let mut state = crate::lock(&self.state);
        let free = match &*state {
            State::Idle | State::Failed(_) => true,
            State::Running {
                scope: running,
                uses,
                ..
            } => *running != scope && *uses == 0,
            State::Changing => false,
        };
        if !free {
            return false;
        }
        let ended = std::mem::replace(&mut *state, State::Changing);
        drop(state);
        drop(ended);
        true
    }

    /// The connection running in `scope`, one more use of it counted, waited for a moment.
    fn taken(&self, scope: Scope) -> Option<Arc<Peer>> {
        let state = crate::lock(&self.state);
        let elsewhere = |state: &mut State| match state {
            State::Changing => true,
            State::Running {
                scope: running,
                uses,
                ..
            } => *running != scope && *uses > 0,
            State::Idle | State::Failed(_) => false,
        };
        let waited = self.change.wait_timeout_while(state, CHECK_STOP, elsewhere);
        let mut state = waited.unwrap_or_else(PoisonError::into_inner).0;
        match &mut *state {
            State::Running {
                scope: running,
                peer,
                uses,
            } if *running == scope => {
                *uses += 1;
                Some(Arc::clone(peer))
            }
            State::Idle | State::Changing | State::Running { .. } | State::Failed(_) => None,
        }
    }

    /// Its state made `next`, and every use that waits told; what it was.
    fn put(&self, next: State) -> State {
        let was = std::mem::replace(&mut *crate::lock(&self.state), next);
        self.change.notify_all();
        was
    }

    /// It did not start ahead of its first use, and `why`.
    pub(crate) fn fail(&self, why: String) {
        self.put(State::Failed(why));
    }

    /// Why it did not start, when it was tried ahead of its first use.
    pub(crate) fn failed(&self) -> Option<String> {
        match &*crate::lock(&self.state) {
            State::Failed(why) => Some(why.clone()),
            State::Idle | State::Changing | State::Running { .. } => None,
        }
    }

    /// Its connection, when it runs, to look at and not to use.
    pub(crate) fn running(&self) -> Option<Arc<Peer>> {
        match &*crate::lock(&self.state) {
            State::Running { peer, .. } => Some(Arc::clone(peer)),
            State::Idle | State::Changing | State::Failed(_) => None,
        }
    }
}

/// A start under way, and what the entry is once it ends, however it does: a use that waits for it
/// is told of a panic too.
struct Changing<'e> {
    entry: &'e Entry,
    next: State,
}

impl Drop for Changing<'_> {
    fn drop(&mut self) {
        self.entry
            .put(std::mem::replace(&mut self.next, State::Idle));
    }
}

impl Lent<'_> {
    pub(crate) fn peer(&self) -> &Peer {
        &self.peer
    }

    /// The connection cannot be relied on: the next use makes another, and this one ends with the
    /// last of its uses.
    pub(crate) fn broken(&self) {
        let mut state = crate::lock(&self.entry.state);
        let ours = matches!(&*state, State::Running { peer, .. } if Arc::ptr_eq(peer, &self.peer));
        if ours {
            // Not its last reference: this use holds one.
            *state = State::Idle;
            self.entry.change.notify_all();
        }
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        // A use that panicked (W8) leaves its peer in a state no one knows.
        if std::thread::panicking() {
            self.broken();
        }
        if let State::Running { peer, uses, .. } = &mut *crate::lock(&self.entry.state)
            && Arc::ptr_eq(peer, &self.peer)
        {
            *uses -= 1;
            self.entry.change.notify_all();
        }
    }
}
