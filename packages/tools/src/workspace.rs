//! The directory the tools work in: where a command runs, and where the paths the model writes
//! resolve. A file may be read anywhere (a dependency's source, a system header), but changed only
//! inside the root, so a slip in a path never touches the rest of the machine; a directory the app
//! keeps to itself (its keys, its records) is never one.

use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use contracts::tool::ToolError;

#[derive(Debug)]
pub struct Workspace {
    /// Canonical, so a path is compared with it after symlinks are resolved.
    root: PathBuf,
    /// Files and directories no tool may read or change, however they are reached (the app's own
    /// key and records): canonical where they exist.
    denied: Vec<PathBuf>,
    /// The environment commands run with, when it is not this process's: one a test gives.
    env: Option<Vec<(String, String)>>,
}

/// A file as it is on disk, by when it was last written and how long it is: one that was changed
/// has another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp(SystemTime, u64);

impl Workspace {
    /// The workspace at `root`, which must exist.
    pub fn new(root: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            root: dunce::canonicalize(root)?,
            denied: vec![],
            env: None,
        })
    }

    /// The same workspace, with `paths` (and everything under them) off limits to the tools.
    /// Relative paths (such as a relative `LLX_SESSIONS` directory that does not exist yet) are
    /// absolutized before canonicalization so they always match resolved absolute tool paths
    /// (P1-10A).
    #[must_use]
    pub fn denying(mut self, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let cwd = std::env::current_dir().ok();
        let base = cwd.as_deref().unwrap_or(&self.root);
        self.denied.extend(paths.into_iter().map(|path| {
            let abs = if path.is_absolute() {
                path
            } else {
                normal(&base.join(&path))
            };
            real(&abs).unwrap_or(abs)
        }));
        self
    }

    /// The same workspace, its commands run with `env` instead of this process's environment.
    #[must_use]
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = Some(env);
        self
    }

    pub fn env(&self) -> Option<&[(String, String)]> {
        self.env.as_deref()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What the app keeps to itself, canonical where it exists: a read-only command's sandbox
    /// leaves it unread where the system can.
    pub(crate) fn denied(&self) -> &[PathBuf] {
        &self.denied
    }

    /// Where `path` points, for reading: relative to the root, or absolute; `~` is the home
    /// directory. `.` and `..` are resolved by name, so the result is clean in reports.
    pub(crate) fn readable(&self, path: &str) -> Result<PathBuf, ToolError> {
        let path = path.trim();
        if path.is_empty() {
            return Err(ToolError::Failed("the path is empty".into()));
        }
        let wanted = resolve(&self.root, path);
        let home = crate::home();
        if beyond(&wanted, &[Some(self.root()), home.as_deref()]) {
            return Err(ToolError::Failed(format!(
                "{path} is on another computer or is a device: a path here is on a drive, or on \
                 the share the workspace is on"
            )));
        }
        if cfg!(windows) && (wanted.components()).any(|part| aliased(part)) {
            return Err(ToolError::Failed(format!(
                "{path} is not how the file is named: Windows reads a name with `:` in it, or \
                 with `.` or a space at its end, as another file's"
            )));
        }
        if !self.denied.is_empty() {
            // Where it really is: a symlink to a denied file is denied too.
            self.allowed(&wanted, &followed(&wanted)?)?;
        }
        Ok(wanted)
    }

    /// The file at `path` as it is now; `None` when there is none that may be read.
    pub fn stamp(&self, path: &str) -> Option<Stamp> {
        let meta = std::fs::metadata(self.readable(path).ok()?).ok()?;
        Some(Stamp(meta.modified().ok()?, meta.len()))
    }

    /// Where `path` points, for changing: as [`Self::readable`], but only inside the root once
    /// symlinks are followed. The result is the real location, so a write through a symlink lands
    /// on its target instead of replacing the link.
    pub(crate) fn writable(&self, path: &str) -> Result<PathBuf, ToolError> {
        let wanted = self.readable(path)?;
        self.inside(&wanted, followed(&wanted)?)
    }

    /// Where `path` itself is, for removing it: as [`Self::writable`], but a symlink at its end is
    /// not followed, so it is the link that goes, never what it points at. Its directory is the
    /// one inside the root, and not one the app keeps to itself.
    pub(crate) fn removable(&self, path: &str) -> Result<PathBuf, ToolError> {
        let wanted = self.readable(path)?;
        let place = match (wanted.parent(), wanted.file_name()) {
            (Some(parent), Some(name)) => followed(parent)?.join(name),
            _ => followed(&wanted)?,
        };
        self.allowed(&wanted, &place)?;
        self.inside(&wanted, place)
    }

    /// Whether `place`, where `wanted` really is, is none of what the app keeps to itself.
    fn allowed(&self, wanted: &Path, place: &Path) -> Result<(), ToolError> {
        let denied = |candidate: &Path| {
            self.denied
                .iter()
                .any(|denied| path_starts_with(candidate, denied))
        };
        if denied(place) || dangling_target(wanted).is_some_and(|target| denied(&target)) {
            return Err(ToolError::Failed(format!(
                "{} is off limits to the tools",
                written(wanted)
            )));
        }
        Ok(())
    }

    /// `real`, where `wanted` really is, when it is inside the root. Exact canonical component
    /// comparison is required here so sibling directories differing only in case on case-sensitive
    /// macOS/Windows volumes are never treated as inside the workspace.
    fn inside(&self, wanted: &Path, real: PathBuf) -> Result<PathBuf, ToolError> {
        if !real.starts_with(&self.root) {
            return Err(ToolError::Failed(format!(
                "{} is outside the workspace {}: files are changed only inside it",
                written(wanted),
                written(&self.root)
            )));
        }
        Ok(real)
    }

    /// `path` as a report shows it: relative to the root when inside it, else as it is.
    pub(crate) fn shown(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(inside) if inside.as_os_str().is_empty() => ".".into(),
            Ok(inside) => written(inside),
            Err(_) => written(path),
        }
    }
}

/// `path` as the model reads it and may write it in a command: on Windows with `/`, which its
/// programs take as they do `\`, and which a shell does not read as an escape.
pub fn written(path: &Path) -> String {
    let path = path.display().to_string();
    match cfg!(windows) {
        true => slashed(&path),
        false => path,
    }
}

/// A Windows path with `/` between its names, a network one as it is usually written
/// (`//server/share`), not in the system's own long form (`\\?\UNC\server\share`).
fn slashed(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.strip_prefix("//?/UNC/") {
        Some(share) => format!("//{share}"),
        None => path.strip_prefix("//?/").unwrap_or(&path).to_string(),
    }
}

/// Where `path`, as a model wrote it, points from `root`: relative to it, or absolute; `~` is the
/// home directory; `.` and `..` resolved by name. What every tool reads a path as before it checks
/// it, and what a hook is told it is.
pub fn resolve(root: &Path, path: &str) -> PathBuf {
    let path = path.trim();
    let given = match cfg!(windows).then(|| drive(path)).flatten() {
        Some(path) => PathBuf::from(path),
        None => home(path).unwrap_or_else(|| PathBuf::from(path)),
    };
    normal(&root.join(given))
}

/// `/c/work` as Git's bash prints a path on a Windows drive, as Windows names it: `C:/work`.
fn drive(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let (letter, below) = rest.split_once('/').unwrap_or((rest, ""));
    let one = letter.len() == 1 && letter.bytes().all(|b| b.is_ascii_alphabetic());
    one.then(|| format!("{}:/{below}", letter.to_ascii_uppercase()))
}

/// Whether Windows would look for `path` on another computer or a device, and on none of the shares
/// `own` is on (a project or a home may be on one). Judged by its text, before anything looks at the
/// disk: only to look for such a file is to connect to the server it names and offer it the
/// person's sign-in. A link on a drive that leads to a share is not seen.
pub fn beyond(path: &Path, own: &[Option<&Path>]) -> bool {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let own: Vec<String> = own.iter().flatten().map(|own| text(own)).collect();
    cfg!(windows) && strays(&text(path), &own)
}

/// [`beyond`] by the paths as Windows writes them.
fn strays(path: &str, own: &[String]) -> bool {
    // A device's name may lead anywhere (`//?/UNC/server`), so it is nobody's own.
    let shares = |own: &String| share(own).filter(|(server, _)| server != "?" && server != ".");
    share(path).is_some_and(|share| !own.iter().filter_map(shares).any(|own| own == share))
}

/// The server and the share a Windows path names: two separators lead it, but in the system's long
/// form of a drive (`\\?\C:\`). That form, of a share too, is read as it is written, with
/// backslashes alone: with any other the system resolves a `..` in it past the server.
fn share(path: &str) -> Option<(String, String)> {
    let long = path.strip_prefix(r"\\?\");
    let drive = |rest: &str| {
        let mut letters = rest.chars();
        letters.next().is_some_and(|c| c.is_ascii_alphabetic())
            && letters.next() == Some(':')
            && letters.next().is_none_or(|c| c == '\\')
    };
    if long.is_some_and(drive) {
        return None;
    }
    let rest = match long.and_then(|rest| rest.strip_prefix(r"UNC\")) {
        Some(rest) => rest,
        None => path.strip_prefix(['/', '\\'])?.strip_prefix(['/', '\\'])?,
    };
    let mut names = rest.split(['/', '\\']).map(str::to_lowercase);
    Some((names.next()?, names.next().unwrap_or_default()))
}

/// Whether a name in a path is one Windows reads as another file's: a stream of it (`key::$DATA`),
/// or its name with dots or spaces the system drops (`.git.`). What a rule, or the check that keeps
/// `.git` and the app's own files, knows the file by would be passed by.
fn aliased(part: Component) -> bool {
    matches!(part, Component::Normal(name) if {
        let name = name.to_string_lossy();
        name.contains(':') || name.ends_with(['.', ' '])
    })
}

/// `~` or `~/rest` in the home directory, when it is known.
fn home(path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix('~')?;
    if !(rest.is_empty() || rest.starts_with(std::path::is_separator)) {
        return None;
    }
    Some(crate::home()?.join(rest.trim_start_matches(std::path::is_separator)))
}

/// `path` with `.` dropped and each `..` taking off the name before it, without touching the disk.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                out.push(other);
            }
        }
    }
    out
}

/// [`real`], its failure told the model: a path whose place is not known passes no check.
pub(crate) fn followed(path: &Path) -> Result<PathBuf, ToolError> {
    real(path).map_err(|error| {
        ToolError::Failed(format!(
            "where {} leads cannot be told: {error}",
            written(path)
        ))
    })
}

/// `path` with its deepest existing ancestor canonicalized: symlinks on the way are followed, and
/// the names that do not exist yet (a file to create) are kept as they are. An error when the place
/// cannot be told, though the system may still reach it: it follows links one by one, through a
/// place longer than a path may be too.
pub(crate) fn real(path: &Path) -> io::Result<PathBuf> {
    let mut existing = path.to_path_buf();
    let mut missing = vec![];
    loop {
        let error = match dunce::canonicalize(&existing) {
            Ok(canonical) => {
                return Ok(
                    (missing.iter().rev()).fold(canonical, |acc: PathBuf, name| acc.join(name))
                );
            }
            Err(error) => error,
        };
        // Missing by the system's own word. A link that leads nowhere is such a name itself, but
        // nothing is under it: what it names may be made later, elsewhere.
        let gone = std::fs::metadata(&existing)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        if !gone || (!missing.is_empty() && existing.is_symlink()) {
            return Err(error);
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return Ok(path.to_path_buf()),
        }
    }
}

/// Whether `path` starts with `prefix`, matching normal names ASCII-case-insensitively on macOS
/// and Windows for conservative deny checks (fail-closed on case-insensitive volumes).
pub(crate) fn path_starts_with(path: &Path, prefix: &Path) -> bool {
    if !cfg!(any(target_os = "macos", windows)) {
        return path.starts_with(prefix);
    }
    let mut parts = path.components();
    prefix.components().all(|want| {
        parts.next().is_some_and(|got| match (want, got) {
            (Component::Normal(a), Component::Normal(b)) => a
                .to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy()),
            (a, b) => a == b,
        })
    })
}

/// When `path` is a dangling symlink, the resolved target it points toward (canonicalized up to
/// its deepest existing ancestor) so denied paths cannot be referenced via a dangling link.
fn dangling_target(path: &Path) -> Option<PathBuf> {
    if !path.is_symlink() || dunce::canonicalize(path).is_ok() {
        return None;
    }
    let target = std::fs::read_link(path).ok()?;
    let joined = if target.is_absolute() {
        target
    } else {
        path.parent()?.join(target)
    };
    let normalized = normal(&joined);
    Some(real(&normalized).unwrap_or(normalized))
}

/// If `git_path` is a regular file (worktree/submodule `gitdir: ...` pointer), resolve the real
/// git directory it references so neither sandboxes nor `apply_patch` can modify it unconfined;
/// fail closed if unreadable or malformed (P1-10B).
pub(crate) fn worktree_gitdir(root: &Path, git_path: &Path) -> io::Result<Option<PathBuf>> {
    use std::io::Read as _;
    match std::fs::metadata(git_path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let mut text = String::new();
    std::fs::File::open(git_path)?
        .take(4096)
        .read_to_string(&mut text)?;
    let Some(raw) = text
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("gitdir:"))
        .map(str::trim)
    else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "empty gitdir pointer",
        ));
    }
    real(&root.join(raw)).map(Some)
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
