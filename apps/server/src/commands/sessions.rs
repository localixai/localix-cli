//! `llx sessions`, `llx resume`, `llx fork` and `llx spend`: every run is a session kept as a
//! write-ahead JSON Lines file of its tasks, steps, conversation messages, and `/rewind`
//! checkpoints, so `resume` continues the conversation in the same workspace (or starts a fresh
//! one summarized from earlier tasks when continued elsewhere).

mod follow;

pub(crate) use follow::follow;

use std::path::{Path, PathBuf};

use contracts::history::{History, HistoryError, Session};
use session::Sessions;

use crate::cli::RunOptions;
use crate::commands::run::{self, Kind};
use crate::error::{self, Failure};
use crate::exit;
use crate::printable::{clipped, one_line, printable};

/// Sessions listed at most.
const LISTED: usize = 30;
/// Characters of a session's first task in the list.
const TASK_CHARS: usize = 60;

/// Where sessions are kept: `LLX_SESSIONS` (absolutized against cwd, left with its external
/// permissions untouched, P1-09/P1-10A), else `~/.llx/sessions` (explicitly tightened to `0700`).
pub(crate) fn store() -> Sessions {
    let dir = match std::env::var_os("LLX_SESSIONS").filter(|dir| !dir.is_empty()) {
        Some(dir) => {
            let path = PathBuf::from(dir);
            if path.is_absolute() {
                path
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(&path))
                    .unwrap_or(path)
            }
        }
        None => {
            let owned = tools::home()
                .unwrap_or_default()
                .join(".llx")
                .join("sessions");
            let _ = session::held::ensure_private_dir(&owned);
            owned
        }
    };
    Sessions { dir }
}

pub(crate) fn list() -> Result<i32, Failure> {
    let store = store();
    let (agents, all): (Vec<session::Summary>, Vec<session::Summary>) = store
        .summaries()
        .into_iter()
        .partition(session::Summary::is_agent);
    let with_tasks: Vec<session::Summary> = all.into_iter().filter(|s| s.turns > 0).collect();
    if with_tasks.is_empty() {
        error::print("No saved sessions.\n")?;
        return Ok(exit::OK);
    }
    let shown_count = with_tasks.len().min(LISTED);
    let rows: String = with_tasks[..shown_count]
        .iter()
        .map(|s| row_summary(s, children_summary(s, &agents)))
        .collect();
    error::print(&rows)?;
    // Those `LISTED` did not come to, counted from the index alone. On stderr: stdout stays rows,
    // for a script.
    let older = with_tasks.len().saturating_sub(LISTED);
    if older > 0 {
        let older = crate::output::count(older, "older session");
        let dir = home_relative(&store.dir);
        error::note(&format!("… {older} in {dir}\n"));
    }
    Ok(exit::OK)
}

/// How many of `agents` `session` started.
fn children_summary(session: &session::Summary, agents: &[session::Summary]) -> usize {
    agents
        .iter()
        .filter(|agent| agent.parent.as_deref() == Some(session.id.as_str()))
        .count()
}

/// One session as `llx sessions` lists it, rendered from cached index metadata without decoding
/// conversations or blobs.
fn row_summary(session: &session::Summary, agents: usize) -> String {
    let shown = called(&session.title, &session.first_goal);
    let place = match session.workspace.as_str() {
        "" => "?".to_string(),
        dir => printable(&home_relative(Path::new(dir))),
    };
    let tasks = match session.turns {
        1 => "1 task ".to_string(),
        n => format!("{n} tasks"),
    };
    let agents = match agents {
        0 => String::new(),
        n => format!("  ({})", crate::output::count(n, "agent")),
    };
    format!(
        "{}  {:>10}  {tasks:>8}  {place}  {shown}{agents}\n",
        printable(&session.id),
        ago(session.updated)
    )
}

/// A session as the interface's list shows it, from cached index metadata (`2 h ago · 4 tasks`).
pub(crate) fn brief_summary(session: &session::Summary) -> (String, String) {
    let ago = ago(session.updated);
    let tasks = crate::output::count(session.turns, "task");
    (
        called(&session.title, &session.first_goal),
        format!("{ago} · {tasks}"),
    )
}

#[cfg(test)]
fn as_summary(session: &Session) -> session::Summary {
    session::Summary {
        id: session.id.clone(),
        created: session.created,
        updated: session.updated,
        workspace: session.workspace.clone(),
        parent: session.parent.clone(),
        forked_from: session.forked_from.clone(),
        name: session.name.clone(),
        title: session.title.clone(),
        first_goal: session
            .turns
            .first()
            .map_or_else(String::new, |t| t.goal.clone()),
        turns: session.turns.len(),
    }
}

#[cfg(test)]
fn row(session: &Session, agents: usize) -> String {
    row_summary(&as_summary(session), agents)
}

#[cfg(test)]
fn brief(session: &Session) -> (String, String) {
    brief_summary(&as_summary(session))
}

/// `3 min ago`, `2 h ago`, `5 d ago`.
fn ago(at: u64) -> String {
    let seconds = crate::clock::now().saturating_sub(at);
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

/// What a list calls a session: its title, else its first task on one line, cut.
pub(crate) fn called(title: &str, first: &str) -> String {
    if !title.is_empty() {
        return printable(title);
    }
    clipped(&printable(&one_line(first)), TASK_CHARS)
}

/// Whether the person's `session` ran in `dir`: an agent's is reached only through its parent's
/// (it goes on there, its turns are counted there).
pub(crate) fn ran_in(session: &Session, dir: &str) -> bool {
    session.workspace == dir && !session.is_agent()
}

/// `dir` with the home directory written `~`, as a person recognizes it.
pub(crate) fn home_relative(dir: &Path) -> String {
    // The workspace is written as it really is, so a home reached through a link (macOS's
    // `/tmp`, `/var`) is looked for as it really is too.
    let home = tools::home();
    let home = home.as_deref();
    let real = home.and_then(|home| dunce::canonicalize(home).ok());
    let inside =
        (home.into_iter().chain(real.as_deref())).find_map(|home| dir.strip_prefix(home).ok());
    match inside {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => dir.display().to_string(),
    }
}

/// `llx resume` and `llx exec resume`: the session `id` names, else the newest one that ran in
/// this workspace (else the newest of all, said so), going on with `prompt` as `kind`. Selects
/// the session from cached metadata alone so the WAL is decoded only once under its writer lock
/// in [`run::run`] (P2-10).
pub(crate) fn resume(
    id: Option<&str>,
    prompt: Option<&str>,
    options: RunOptions,
    kind: Kind,
    front: &'static dyn run::Front,
) -> Result<i32, Failure> {
    let root = run::root(&options)?;
    let here = root.root().display().to_string();
    let (session_id, place) = chosen_meta(id, &here)?;
    if !place.is_empty() && place != here {
        error::note(&format!(
            "llx: session {} ran in {}; this one runs in {here}\n",
            printable(&session_id),
            printable(&place)
        ));
    }
    run::run(prompt, options, Some(session_id), kind, front)
}

/// Enrich [`HistoryError::Held`] with lock-owner PID/host and actionable `--follow`/`fork` hints,
/// preserving the original message verbatim.
pub(crate) fn held_hint(store: &Sessions, error: &HistoryError) -> String {
    let base = error.to_string();
    let HistoryError::Held(id) = error else {
        return base;
    };
    let clean_id = printable(id);
    let owner = store.held_owner(id).map_or_else(String::new, |owner| {
        format!(" (pid {} on {})", owner.pid, printable(&owner.host))
    });
    format!(
        "{base}{owner}; watch read-only with `llx resume --follow {clean_id}` or branch with `llx fork {clean_id}`"
    )
}

/// `llx fork`: branch `id` (or the newest session here) into a new independent session with full
/// conversation and checkpoints preserved, then open it at the terminal.
pub(crate) fn fork(
    id: Option<&str>,
    prompt: Option<&str>,
    options: RunOptions,
    front: &'static dyn run::Front,
) -> Result<i32, Failure> {
    // Validate terminal, modes, rules, and model choice before materializing a forked session.
    run::preflight_session(prompt, &options)?;
    let root = run::root(&options)?;
    let here = root.root().display().to_string();
    let (source_id, place) = chosen_meta(id, &here)?;
    if !place.is_empty() && place != here {
        error::note(&format!(
            "llx: session {} ran in {}; this fork starts a fresh conversation in {here}\n",
            printable(&source_id),
            printable(&place)
        ));
    }
    let forked = store()
        .fork(&source_id, &here)
        .map_err(|why| Failure::Environment(why.to_string()))?;
    error::note(&format!(
        "llx: forked {} -> {}\n",
        printable(&source_id),
        printable(&forked.id)
    ));
    run::run(prompt, options, Some(forked.id), Kind::Session, front)
}

/// `llx spend`: what the session `id` names spent, else the newest one of this directory (else
/// the newest of all), on stdout.
pub(crate) fn spend(id: Option<&str>) -> Result<i32, Failure> {
    let here = std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    error::print(&crate::spend::report(&chosen(id, &here)?))?;
    Ok(exit::OK)
}

/// Select a session's `(id, workspace)` from cached metadata summaries without decoding full WAL
/// conversations or blobs (P2-10).
fn chosen_meta(id: Option<&str>, here: &str) -> Result<(String, String), Failure> {
    let store = store();
    let usage =
        |why: HistoryError| Failure::Usage(format!("{why}: `llx sessions` lists the saved ones"));
    if let Some(id) = id {
        let place = store.workspace_of(id).map_err(usage)?;
        return Ok((id.to_string(), place));
    }
    let all = store.summaries();
    let pick = all
        .iter()
        .find(|s| s.turns > 0 && s.workspace == here && !s.is_agent())
        .or_else(|| all.iter().find(|s| s.turns > 0 && !s.is_agent()))
        .ok_or_else(|| usage(HistoryError::Empty))?;
    Ok((pick.id.clone(), pick.workspace.clone()))
}

/// The session `id` names, else the newest one that ran `here`, else the newest of all.
fn chosen(id: Option<&str>, here: &str) -> Result<Session, Failure> {
    let store = store();
    let session = match id {
        Some(id) => store.load(id),
        None => {
            let newest = |wanted: &dyn Fn(&Session) -> bool| store.newest(1, wanted).pop();
            newest(&|session| ran_in(session, here))
                .or_else(|| newest(&|session| !session.is_agent()))
                .ok_or(HistoryError::Empty)
        }
    };
    session.map_err(|why| Failure::Usage(format!("{why}: `llx sessions` lists the saved ones")))
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
