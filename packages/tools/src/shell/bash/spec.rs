//! What the model reads of `bash`: its description and its arguments. An agent's session, which
//! keeps no jobs, reads the same words as the main one: its requests then start as the main
//! session's do, and the provider's prompt cache holds for both.

use serde_json::{Value, json};

use super::super::background::{MAX_BACKGROUND_MS, WAIT_MS};
use super::MAX_TIMEOUT_MS;

/// How to run a command and read what it prints; `{shell}` is the shell this system runs
/// commands with.
const RUN: &str = "Run a shell command (`{shell}`) in the workspace root, or in `workdir`, and \
return its exit code, wall time and output: stdout and stderr together, as a terminal shows them. \
Use it to read files (`cat`, `sed -n`, `head`), to search (`rg` and `rg --files` where installed, \
`grep`, `find`), and for builds, tests, git and package managers. Each call is a fresh shell: \
`cd` and variables do not carry over, so pass `workdir` or chain with `&&`. Input is closed and \
there is no terminal: never start an interactive program (an editor, a pager, a prompt); pass \
flags like `--yes` or `--no-pager`.
Output: every line a command prints is read again at each later step, so ask for what you need \
(a range of lines, a count, a filter, a comparison a program computes) rather than everything. A \
long output keeps its start and its end (about {shown} characters in all, half that when the \
command fails), a line over 2000 characters is shortened, and the result then names a file with \
the whole output: read the part you need from that file rather than running the command again. A \
non-zero exit is reported as output, not as a failure; a check piped into a filter (`| tail`) \
reports the filter's exit code, so read the check's own result.";

/// What becomes of a command that runs long.
const TIME: &str = "
Time: a command still running after 120 s (or `timeout_ms`, if less) is not killed: it moves to \
the background as a job of `jobs`, and its end comes back to you on its own as a `<background>` \
message; `run_in_background` starts one there at once (a long build or test run), named by \
`description`. Do not poll or sleep for it, and do not start a second copy: `jobs stop` ends it. \
A job is stopped at its limit and when the session ends, so what must keep running after the \
task (a service the user wants left up) is not a job: start it detached in an ordinary command \
(`nohup <command> > <log> 2>&1 &`), then check that it answers. A command that should end \
quickly and has not is more likely stuck (a loop, a wait) than slow: find why before waiting \
again. Where the session keeps no jobs (an agent's), the command is killed with everything it \
started after `timeout_ms` (default 120000, at most 600000).";

const SANDBOX: &str = "
Sandbox: where the context says commands run in a sandbox, one that must write outside the \
workspace, reach the network or open a socket (a server) sets `escalate`: the person is asked to \
let it run as it is.";

/// The description, `shown` characters of a long output kept.
pub(super) fn description(shell: &str, shown: usize) -> String {
    let run = (RUN.replace("{shell}", shell)).replace("{shown}", &shown.to_string());
    format!("{run}{TIME}{SANDBOX}")
}

/// The arguments of a command run to its end. The command is held to no length: a host that
/// writes a call by its schema makes a string so held one with no escape in it, and a command
/// then arrives with no newline, quote or backslash. An empty one is answered as a call.
pub(super) fn parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {"type": "string", "description": "The command to run."},
            "timeout_ms": {"type": "integer", "minimum": 1, "maximum": MAX_BACKGROUND_MS,
                "description": format!("How long to wait for it, in milliseconds, at most \
                    {WAIT_MS} where the session keeps jobs (then it moves to the background), \
                    else {MAX_TIMEOUT_MS} (then it is killed); with `run_in_background`, how \
                    long the job may run (at most {MAX_BACKGROUND_MS}).")},
            "run_in_background": {"type": "boolean",
                "description": "Start it in the background at once, as a job whose end comes \
                    back to you on its own."},
            "description": {"type": "string",
                "description": "With `run_in_background`: a few words naming the job, as it is \
                    listed. Left out otherwise."},
            "workdir": {"type": "string",
                "description": "The directory to run it in, relative to the workspace root."},
            "escalate": {"type": "boolean",
                "description": "Run it outside the sandbox, as it is, once the person allows it: \
                    only for a command that must write outside the workspace or reach the network."},
        },
        "required": ["command"],
        "additionalProperties": false,
    })
}
