//! The plugins a run loads (ARCHITECTURE.md G1-G7): read once per process from the person's
//! settings (`plugins` in `settings.json`) and `--plugin-dir`, never from the repository (G2),
//! their files checked by flowschema behind `plugins::Check` (`schemas.rs`, P8); what did not load
//! logged and told once (G7). Their skills are listed in the context (G3), their hooks run as a
//! prompt is taken and around each call (`hooked.rs`, G5, G6), their servers reached through
//! `bash`'s MCP action (G4).

mod hooked;
mod run;
mod schemas;

pub(crate) use hooked::{Hooked, Who, refused, settled};

use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "testing"))]
use std::sync::LazyLock;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use ::plugins::answer::Answer;
use ::plugins::input::Common;
use ::plugins::{Event, Plugin, Transport};
use serde_json::Value;

/// The plugins of the run.
pub(crate) struct Plugins {
    list: Vec<Plugin>,
    /// A line for each thing that did not load, told the person once.
    problems: Vec<String>,
    told: AtomicBool,
    check: schemas::Schemas,
}

static LOADED: OnceLock<Plugins> = OnceLock::new();
/// Characters of a skill's description its command shows.
const MOST_SAID: usize = 80;
#[cfg(any(test, feature = "testing"))]
static NONE: LazyLock<Plugins> = LazyLock::new(|| Plugins::of(vec![], vec![]));

impl Plugins {
    fn of(list: Vec<Plugin>, problems: Vec<String>) -> Self {
        Self {
            list,
            problems,
            told: AtomicBool::new(false),
            check: schemas::Schemas::default(),
        }
    }

    /// No plugin: a test's run.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn none() -> &'static Self {
        &NONE
    }

    /// The process's plugins: the settings' and `dirs` (`--plugin-dir`), loaded at the first
    /// call; each problem logged as it is found.
    pub(crate) fn loaded(dirs: &[PathBuf]) -> &'static Self {
        LOADED.get_or_init(|| load(dirs))
    }

    /// The process's plugins once they are loaded, else none.
    pub(crate) fn current() -> Option<&'static Self> {
        LOADED.get()
    }

    /// Each skill as a command the person may type (G3): its name, and its description's start.
    pub(crate) fn commands(&self) -> Vec<(String, String)> {
        (self.list.iter().flat_map(|plugin| &plugin.skills))
            .map(|skill| {
                let words: Vec<&str> = skill.description.split_whitespace().collect();
                let mut what = words.join(" ");
                if let Some((at, _)) = what.char_indices().nth(MOST_SAID) {
                    what.truncate(at);
                    what.push('\u{2026}');
                }
                (skill.name.clone(), what)
            })
            .collect()
    }

    /// The task `/name rest` asks for when `name` is a skill (G3): to read its `SKILL.md` and
    /// follow it, with what the person wrote after the name.
    pub(crate) fn skill_task(&self, text: &str) -> Option<String> {
        let command = text.trim().strip_prefix('/')?;
        let (name, rest) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        let skill = (self.list.iter().flat_map(|plugin| &plugin.skills))
            .find(|skill| skill.name == name)?;
        let asked = format!(
            "Use the skill {name}: read {} with bash and follow it.",
            skill.path.display()
        );
        Some(match rest.trim() {
            "" => asked,
            rest => format!("{asked}\n\n{rest}"),
        })
    }

    /// What did not load, the first time it is asked: the lines to tell the person.
    pub(crate) fn untold(&self) -> Option<String> {
        let first = !self.told.swap(true, Ordering::SeqCst);
        (first && !self.problems.is_empty()).then(|| self.problems.join(""))
    }

    /// Whether any plugin loaded.
    pub(crate) fn any(&self) -> bool {
        !self.list.is_empty()
    }

    /// Whether a handler runs on `event`.
    pub(crate) fn hooks(&self, event: Event) -> bool {
        let on = |plugin: &Plugin| plugin.handlers.iter().any(|(at, _)| *at == event);
        self.list.iter().any(on)
    }

    /// Every handler of `event` run with `input`, each plugin's in order; their answers.
    /// Every handler of `event` given `input`, each stopped with all it started once `stop` says.
    pub(crate) fn run(
        &self,
        event: Event,
        input: &Value,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Answer> {
        run::all(&self.list, event, input, &self.check, stop)
    }

    /// The plugins' MCP servers, for `bash`'s MCP action (G4): none when they have none.
    pub(crate) fn pool(&self) -> Option<tools::mcp::Pool> {
        let mut named = std::collections::HashSet::new();
        let servers: Vec<tools::mcp::Server> = (self.list.iter())
            .flat_map(|plugin| plugin.servers.iter().map(move |server| (plugin, server)))
            .filter_map(|(plugin, server)| {
                // A name an earlier plugin's server took is told apart by its plugin's.
                let name = (1..)
                    .map(|nth| match nth {
                        1 => server.key.clone(),
                        2 => format!("{}:{}", plugin.name, server.key),
                        nth => format!("{}:{}:{nth}", plugin.name, server.key),
                    })
                    .find(|name| named.insert(name.clone()))
                    .unwrap_or_else(|| server.key.clone());
                reached(plugin, &name, &server.transport)
            })
            .collect();
        (!servers.is_empty()).then(|| tools::mcp::Pool::of_plugins(servers))
    }

    /// The `<skills>` block of the context: each skill the model may use, where to read it (G3).
    pub(crate) fn skills(&self) -> String {
        let lines: Vec<String> = (self.list.iter().flat_map(|plugin| &plugin.skills))
            .map(|skill| {
                let description = skill.description.split_whitespace().collect::<Vec<_>>();
                let path = skill.path.display();
                format!("- {}: {} ({path})", skill.name, description.join(" "))
            })
            .collect();
        match lines.is_empty() {
            true => String::new(),
            false => format!(
                "<skills>\nThe person's plugins give these skills: each is a folder of \
                 instructions for one kind of task. When a task matches a skill's description, \
                 read its SKILL.md with bash before you start, and follow it; the files it names \
                 are in its folder.\n{}\n</skills>",
                lines.join("\n")
            ),
        }
    }

    /// A prompt taken in the session `session` working in `cwd` (§7.3.4, §7.3.5): `SessionStart`
    /// first when it `opens` the session, then `UserPromptSubmit`; what they add for the model,
    /// tagged, or the reasons a handler refused the prompt. Once `stop` says (the person stopped
    /// the task), each handler is stopped with all it started and gives nothing.
    pub(crate) fn taken(
        &self,
        session: &str,
        cwd: &str,
        prompt: &str,
        opening: Opening,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Taken {
        let common = Common { session, cwd };
        let mut added = match opening {
            Opening::Waiting(started) => started,
            Opening::New if self.hooks(Event::SessionStart) => {
                contexts(self.run(Event::SessionStart, &common.session_start(), stop))
            }
            Opening::New | Opening::Open => vec![],
        };
        if self.hooks(Event::UserPromptSubmit) {
            let answers = self.run(Event::UserPromptSubmit, &common.prompt(prompt), stop);
            let refused = denials(&answers);
            if !refused.is_empty() {
                // The session's first model request is still to come: the start's context waits
                // for it (§7.3.4), the refused prompt's never reaches it (§7.3.5).
                return Taken::Refused {
                    reason: refused.join(" "),
                    started: added,
                };
            }
            added.extend(contexts(answers));
        }
        Taken::Added(tagged(&added))
    }
}

/// Where a session's `SessionStart` stands (§7.3.4): it runs once, before the session's first
/// model request, whose context holds what it added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Opening {
    /// Not run: a new session's first prompt runs it.
    New,
    /// Run, its first prompt refused: what it added waits for the first prompt taken.
    Waiting(Vec<String>),
    /// Its first request made, or a session resumed: it never runs.
    Open,
}

/// What a prompt's hooks came to.
pub(crate) enum Taken {
    /// What they add for the model: nothing, or a block for the end of the goal.
    Added(String),
    /// A handler refused it, and why; what the session's start added, which waits.
    Refused {
        reason: String,
        started: Vec<String>,
    },
}

/// The contexts `answers` give, in order.
fn contexts(answers: Vec<Answer>) -> Vec<String> {
    let context = |answer| match answer {
        Answer::Context(text) => Some(text),
        Answer::Nothing
        | Answer::Failed(_)
        | Answer::Allow
        | Answer::Deny(_)
        | Answer::Continue(_) => None,
    };
    answers.into_iter().filter_map(context).collect()
}

/// The reasons `answers` refuse with.
fn denials(answers: &[Answer]) -> Vec<String> {
    let reason = |answer: &Answer| match answer {
        Answer::Deny(reason) => Some(reason.clone()),
        Answer::Nothing
        | Answer::Failed(_)
        | Answer::Context(_)
        | Answer::Allow
        | Answer::Continue(_) => None,
    };
    answers.iter().filter_map(reason).collect()
}

/// Contexts the hooks add, as data where the model reads them (G6, C5); empty for none.
fn tagged(contexts: &[String]) -> String {
    match contexts.is_empty() {
        true => String::new(),
        false => format!(
            "<hook_context>\n{}\n</hook_context>",
            contexts.join("\n</hook_context>\n<hook_context>\n")
        ),
    }
}

/// The plugins of the settings and of `dirs`, read and checked; each problem logged.
/// The MCP client's server for a plugin's server reached by `transport`, named `name` (G4): a
/// stdio one runs in its folder with the plugin's two folders; a remote one is gated at each use,
/// as an editor's is (B6). One the client cannot take is logged and left out: the plugin's
/// package checked its address and headers, so none is expected.
fn reached(plugin: &Plugin, name: &str, transport: &Transport) -> Option<tools::mcp::Server> {
    match transport {
        Transport::Stdio {
            program,
            args,
            env,
            cwd,
        } => {
            let command = match program {
                ::plugins::Program::Bare(name) => PathBuf::from(name),
                ::plugins::Program::At(path) => path.clone(),
            };
            let places = [cwd.as_path(), &plugin.root, &plugin.data];
            let server =
                tools::mcp::Server::plugin(name, &command, args.clone(), env.clone(), places);
            Some(server)
        }
        Transport::Http { url, headers } => {
            let places = [plugin.root.as_path(), plugin.data.as_path()];
            match tools::mcp::Server::remote(name, url, headers.clone(), places) {
                Ok(server) => Some(server),
                Err(why) => {
                    log::warn!(
                        "the MCP server {name} of plugin {} is left out: {why}",
                        plugin.name
                    );
                    None
                }
            }
        }
    }
}

fn load(dirs: &[PathBuf]) -> Plugins {
    let settings = crate::choice::settings_path();
    let mut all = settings.as_deref().map(from_settings).unwrap_or_default();
    all.extend(dirs.iter().cloned());
    if all.is_empty() {
        return Plugins::of(vec![], vec![]);
    }
    let data = (settings.as_deref().and_then(Path::parent))
        .map_or_else(|| std::env::temp_dir().join("llx"), Path::to_path_buf)
        .join("plugins")
        .join("data");
    let check = schemas::Schemas::default();
    let (list, problems) = ::plugins::load(&all, &data, &check);
    let problems = (problems.iter())
        .map(|problem| {
            let line = format!("plugin {}: {}", problem.path.display(), problem.what);
            log::warn!("{line}");
            format!("llx: {line}\n")
        })
        .collect();
    Plugins {
        check,
        ..Plugins::of(list, problems)
    }
}

/// The plugin folders the settings file at `path` names under `plugins`, `~/` taken as the home
/// and a relative one as the settings' folder's: never the repository's, where llx runs (G2).
fn from_settings(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let settings: Value = serde_json::from_str(&text).unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let beside = path.parent().unwrap_or_else(|| Path::new("/"));
    (settings["plugins"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(|dir| match (dir.strip_prefix("~/"), &home) {
            (Some(rest), Some(home)) => home.join(rest),
            (Some(_) | None, _) => beside.join(dir),
        })
        .collect()
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;
