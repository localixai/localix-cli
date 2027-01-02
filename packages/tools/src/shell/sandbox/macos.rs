//! The sandbox on macOS: Seatbelt, through `/usr/bin/sandbox-exec` (never one found on `PATH`,
//! which a command could replace) and a profile closed by default.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// What a confined command may do; everything else is refused. `SCRATCH` is its own directory.
/// No `network*`, `mach-lookup` beyond the user database, `appleevent-send` or launchd: nothing
/// that would ask another process to act for it.
const PROFILE: &str = include_str!("read-only.sb");

/// What a workspace command may write besides: `ROOT` but its `.git` (`GIT`, where it really is,
/// a link followed) and a nested repository's (any path with a `.git` name in it, in any case, as
/// a macOS volume takes `.GIT` as `.git`, one made anew too), as a hook written there would run
/// unconfined at the person's next commit there. The regex names no path, so no path is ever read
/// as its syntax; a `.git` above `ROOT` matches too, and leaves a workspace inside one unwritten.
const WORKSPACE: &str = include_str!("workspace.sb");

pub(super) fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| Path::new(SANDBOX_EXEC).is_file())
}

/// `sh -c command` under the profile, the scratch directory `scratch`, `writes` and the folders
/// `also` its writable places and `kept` neither read nor written (a later rule wins over an earlier one).
pub(super) fn shell(
    command: &str,
    scratch: &Path,
    writes: Option<&Path>,
    kept: &[PathBuf],
    also: &[PathBuf],
) -> io::Result<Command> {
    if !available() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{SANDBOX_EXEC} is missing: the command could not be confined to reading"),
        ));
    }
    let mut profile = PROFILE.to_string();
    let mut shell = Command::new(SANDBOX_EXEC);
    // As parameters, so a path is never read as the profile's syntax.
    shell.arg(format!("-DSCRATCH={}", scratch.display()));
    if let Some(root) = writes {
        profile.push_str(WORKSPACE);
        let dot_git = root.join(".git");
        let git = crate::workspace::real(&dot_git).map_err(|error| {
            let why = format!("where the workspace's .git leads cannot be told: {error}");
            io::Error::new(error.kind(), why)
        })?;
        shell.arg(format!("-DROOT={}", root.display()));
        shell.arg(format!("-DGIT={}", git.display()));
        if let Some(gitdir) =
            crate::workspace::worktree_gitdir(root, &dot_git).map_err(|error| {
                let why = format!("where the workspace's gitdir leads cannot be told: {error}");
                io::Error::new(error.kind(), why)
            })?
        {
            let _ = writeln!(profile, "(deny file-write* (subpath (param \"GITDIR\")))");
            shell.arg(format!("-DGITDIR={}", gitdir.display()));
        }
    }
    for (at, path) in also.iter().enumerate() {
        let canonical = crate::workspace::real(path).unwrap_or_else(|_| path.clone());
        let _ = writeln!(
            profile,
            "(allow file-write* (subpath (param \"ALSO{at}\")))"
        );
        shell.arg(format!("-DALSO{at}={}", canonical.display()));
    }
    for (at, path) in kept.iter().enumerate() {
        let _ = writeln!(
            profile,
            "(deny file-read* file-write* (subpath (param \"KEPT{at}\")))"
        );
        shell.arg(format!("-DKEPT{at}={}", path.display()));
    }
    shell.arg("-p").arg(profile).args(["sh", "-c", command]);
    super::super::os::lead(&mut shell);
    Ok(shell)
}
