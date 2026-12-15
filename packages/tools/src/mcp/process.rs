//! One bounded stdio connection to a child in the ordinary shell's process session and sandbox:
//! a line of JSON-RPC each way, and MCP's stdio shutdown.

mod environment;
mod wire;

use std::io::Write;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

pub(super) use self::wire::{MAX_FRAME, frame};
use self::wire::{Out, read};
use super::config::{Server, Transport};
use super::failure::Failure;
use super::peer::{GRACE, In};
use crate::shell::{self, Held, Quiet, Scope, Tracked};
use crate::workspace::Workspace;

/// A running server's process, its input and the threads that write and read it.
pub(super) struct Pipe {
    child: Child,
    _tracked: Tracked,
    _sandbox: Held,
    send: SyncSender<Out>,
}

impl Pipe {
    /// `server` launched in `scope`, what it writes handed to `inbound`.
    pub(super) fn start(
        server: &Server,
        workspace: &Workspace,
        hidden: &[String],
        scope: Scope,
        inbound: SyncSender<In>,
    ) -> Result<Self, Failure> {
        let Transport::Stdio { command, args, env } = &server.transport else {
            return Err(Failure::Broken("not a stdio MCP server"));
        };
        let script = format!("exec {}", argv(command, args));
        let data: Vec<_> = server
            .plugin
            .iter()
            .map(|plugin| plugin.data.clone())
            .collect();
        let made = shell::scoped_writing(&script, scope, workspace, hidden, Quiet::Off, &data);
        let (mut launcher, sandbox) =
            made.map_err(|_private| Failure::Broken("cannot set up the MCP process sandbox"))?;
        let plugin = server.plugin.as_ref();
        environment::give(
            &mut launcher,
            env,
            plugin,
            workspace,
            hidden,
            sandbox.scratch(),
        );
        let cwd = plugin.map_or_else(|| workspace.root(), |plugin| &plugin.cwd);
        let mut child = launcher
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_private| Failure::Broken("cannot launch the MCP process"))?;
        let tracked = shell::track(&child);
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        // Room for a burst of the server's own pings beside our requests.
        let (send, outbound) = sync_channel(16);
        let back = send.clone();
        let pipe = Self {
            child,
            _tracked: tracked,
            _sandbox: sandbox,
            send,
        };
        let mut stdin = stdin.ok_or(Failure::Broken("MCP stdin is missing"))?;
        let stdout = stdout.ok_or(Failure::Broken("MCP stdout is missing"))?;
        std::thread::Builder::new()
            .name("llx-mcp-input".into())
            .spawn(move || {
                for out in outbound {
                    match out {
                        Out::Frame(data) if stdin.write_all(&data).is_ok() => {}
                        Out::Frame(_) | Out::End => break,
                    }
                }
            })
            .map_err(|_private| Failure::Broken("cannot start the MCP writer"))?;
        std::thread::Builder::new()
            .name("llx-mcp-output".into())
            .spawn(move || {
                read(stdout, &inbound, &back);
            })
            .map_err(|_private| Failure::Broken("cannot start the MCP reader"))?;
        Ok(pipe)
    }

    pub(super) fn write(&self, frame: Vec<u8>) -> Result<(), Failure> {
        let not_reading = |_private| Failure::Broken("MCP server is not reading requests");
        self.send.try_send(Out::Frame(frame)).map_err(not_reading)
    }

    /// MCP's stdio shutdown: the server's input closed, then SIGTERM to its group, each followed
    /// by a bounded wait for it to exit (its output closing, which `receive` says); the pipe's
    /// drop kills it last.
    pub(super) fn end(&mut self, receive: &Receiver<In>) {
        // The input ends after what is queued. A writer that takes nothing more is stuck on a
        // server that reads nothing: the end of its input could never reach it, so SIGTERM
        // comes at once.
        let ended = match self.send.try_send(Out::End) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => self.ends(receive, GRACE),
            Err(TrySendError::Full(_)) => false,
        };
        if !ended {
            shell::terminate(&self.child);
            self.ends(receive, GRACE);
        }
    }

    /// Whether the server exited within `grace`: its output closed, then its process gone.
    fn ends(&self, receive: &Receiver<In>, grace: Duration) -> bool {
        let deadline = Instant::now() + grace;
        closed(receive, deadline) && shell::exits_by(&self.child, deadline)
    }
}

impl Drop for Pipe {
    /// Killed last, with all it started, however the pipe ends: after its shutdown, or a start
    /// that failed midway.
    fn drop(&mut self) {
        let _ = shell::kill(&mut self.child);
    }
}

/// Whether the server closed its output by `deadline`, what it wrote meanwhile passed over.
fn closed(receive: &Receiver<In>, deadline: Instant) -> bool {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(left) {
            Ok(_) if !left.is_zero() => {}
            Ok(_) | Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => return true,
        }
    }
}

/// Shell is only a launcher here; each client-supplied word is one literal argument.
pub(super) fn argv(command: &str, args: &[String]) -> String {
    let words = std::iter::once(command).chain(args.iter().map(String::as_str));
    words
        .map(|word| {
            if !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-._@:".contains(&b))
            {
                word.to_owned()
            } else {
                format!("'{}'", word.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
