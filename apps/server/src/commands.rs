//! What each command does. Every command returns its exit code, or a [`Failure`] that [`main`]
//! reports.

mod acp;
mod autocompact;
pub(crate) mod decide;
pub(crate) mod doctor;
pub(crate) mod entry;
pub(crate) mod extras;
pub(crate) mod login;
pub(crate) mod model;
pub(crate) mod repl;
pub(crate) mod rewind;
pub mod run;
pub(crate) mod sessions;
pub(crate) mod signin;
pub(crate) mod update;

use clap::Parser;

use crate::cli::{Cli, Command, ExecCommand, ResumeArgs, joined};
use crate::error::{self, Failure};
use crate::{exit, logs};
use run::{Front, Kind};

/// The process's command line parsed and its command run, a session shown at this terminal
/// through `front`, the binary's side; the process's exit code.
pub fn main(front: &'static dyn Front) -> i32 {
    // llx started by llx, to run the model's programs (B12): it reads and keeps nothing.
    if std::env::args_os().nth(1).as_deref() == Some(tools::mcp::ENGINE.as_ref()) {
        return tools::mcp::engine();
    }
    if let Some(config) = provider_kit::store::dir(crate::app::APP) {
        // Keep the config folder private (0700 on Unix, per-user ACL on Windows) before keys,
        // sessions or logs are written there.
        if let Err(error) = tools::private::folder(&config) {
            error::note(&format!(
                "llx: {} could not be made yours alone ({error}): others of this computer may \
                 read the keys kept there\n",
                config.display()
            ));
        }
        logs::start(&config);
    }
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            // `--help` and `--version` come here too, and are no error; a closed pipe while they
            // print is no error either.
            let _ = error.print();
            return if error.use_stderr() {
                exit::ENVIRONMENT
            } else {
                exit::OK
            };
        }
    };
    let typed: Vec<String> = (std::env::args_os().skip(1))
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let ran = match cli.misplaced(&typed) {
        Some(why) => Err(Failure::Usage(why)),
        None => dispatch(cli, front),
    };
    match ran {
        Ok(code) => code,
        Err(failure) => {
            // The binary's own line, as it has always been logged.
            log::warn!(target: "llx", "ended with exit {}: {failure}", failure.code());
            if let Some(message) = failure.message() {
                error::note(&format!("{message}\n"));
            }
            failure.code()
        }
    }
}

/// Run what `cli` asks for, a session's shown at this terminal by the binary's `front`.
pub(crate) fn dispatch(cli: Cli, front: &'static dyn Front) -> Result<i32, Failure> {
    if cli.update {
        return update::install();
    }
    let kind = match cli.print {
        true => Kind::Exec,
        false => Kind::Session,
    };
    match cli.command {
        None if cli.resume_last => {
            sessions::resume(None, joined(&cli.prompt).as_deref(), cli.run, kind, front)
        }
        None => run::run(joined(&cli.prompt).as_deref(), cli.run, None, kind, front),
        Some(Command::Exec(exec)) => match exec.command {
            None => run::run(
                joined(&exec.prompt).as_deref(),
                exec.run,
                None,
                Kind::Exec,
                front,
            ),
            Some(ExecCommand::Resume(args)) => resumed(args, Kind::Exec, front),
        },
        Some(Command::Acp(mut args)) if args.login => {
            args.run.once = true;
            run::run(Some("/login"), args.run, None, Kind::Session, front)
        }
        Some(Command::Acp(args)) => acp::run(args.run),
        Some(Command::Decide(args)) => decide::decide(&args),
        Some(Command::Resume(args)) => resumed(*args, Kind::Session, front),
        Some(Command::Fork(args)) => forked(*args, front),
        Some(Command::Sessions) => sessions::list(),
        Some(Command::Spend { id }) => sessions::spend(id.as_deref()),
        Some(Command::Logout) => signin::logout(),
        Some(Command::Doctor(args)) => doctor::doctor(&args),
    }
}

/// `resume` and `exec resume`: the session `args` names, going on as `kind`, or followed read-only.
fn resumed(args: ResumeArgs, kind: Kind, front: &'static dyn Front) -> Result<i32, Failure> {
    let (id, prompt) = args.target();
    let id = id.map(str::to_string);
    if args.follow {
        if kind == Kind::Exec {
            return Err(Failure::Usage(
                "`--follow` is for `llx resume`, not `llx exec resume`".into(),
            ));
        }
        if prompt.is_some() {
            return Err(Failure::Usage(
                "`--follow` is read-only and takes no prompt".into(),
            ));
        }
        return sessions::follow(id.as_deref(), &args.run);
    }
    sessions::resume(id.as_deref(), prompt.as_deref(), args.run, kind, front)
}

/// `llx fork`: clone a saved session into a fresh independent session and open it at the terminal.
fn forked(args: ResumeArgs, front: &'static dyn Front) -> Result<i32, Failure> {
    if args.follow {
        return Err(Failure::Usage(
            "`--follow` is for `llx resume`, not `llx fork`".into(),
        ));
    }
    let (id, prompt) = args.target();
    let id = id.map(str::to_string);
    sessions::fork(id.as_deref(), prompt.as_deref(), args.run, front)
}
