//! The directory the tools work in: where a command runs, and where the paths the model writes
//! resolve. A file may be read anywhere (a dependency's source, a system header), but changed only
//! inside the root, so a slip in a path never touches the rest of the machine; a directory the app
//! keeps to itself (its keys, its records) is never one.

use std::io;
use std::path::{Component, Path, PathBuf};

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
    #[must_use]
    pub fn denying(mut self, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        self.denied
            .extend(paths.into_iter().map(|path| real(&path)));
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
        if cfg!(windows) && (wanted.components()).any(|part| aliased(part)) {
            return Err(ToolError::Failed(format!(
                "{path} is not how the file is named: Windows reads a name with `:` in it, or \
                 with `.` or a space at its end, as another file's"
            )));
        }
        if !self.denied.is_empty() {
            // Where it really is: a symlink to a denied file is denied too.
            self.allowed(&wanted, &real(&wanted))?;
        }
        Ok(wanted)
    }

    /// Where `path` points, for changing: as [`Self::readable`], but only inside the root once
    /// symlinks are followed. The result is the real location, so a write through a symlink lands
    /// on its target instead of replacing the link.
    pub(crate) fn writable(&self, path: &str) -> Result<PathBuf, ToolError> {
        let wanted = self.readable(path)?;
        self.inside(&wanted, real(&wanted))
    }

    /// Where `path` itself is, for removing it: as [`Self::writable`], but a symlink at its end is
    /// not followed, so it is the link that goes, never what it points at. Its directory is the
    /// one inside the root, and not one the app keeps to itself.
    pub(crate) fn removable(&self, path: &str) -> Result<PathBuf, ToolError> {
        let wanted = self.readable(path)?;
        let place = match (wanted.parent(), wanted.file_name()) {
            (Some(parent), Some(name)) => real(parent).join(name),
            _ => real(&wanted),
        };
        self.allowed(&wanted, &place)?;
        self.inside(&wanted, place)
    }

    /// Whether `place`, where `wanted` really is, is none of what the app keeps to itself.
    fn allowed(&self, wanted: &Path, place: &Path) -> Result<(), ToolError> {
        if self.denied.iter().any(|denied| place.starts_with(denied)) {
            return Err(ToolError::Failed(format!(
                "{} is off limits to the tools",
                written(wanted)
            )));
        }
        Ok(())
    }

    /// `real`, where `wanted` really is, when it is inside the root.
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

/// Whether a name in a path is one Windows reads as another file's: a stream of it (`key::$DATA`),
/// or its name with dots or spaces the system drops (`.git.`). What a rule, or the check that keeps
/// `.git` and the app's own files, knows the file by would be passed by.
fn aliased(part: Component) -> bool {
    match part {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name.contains(':') || name.ends_with(['.', ' '])
        }
        Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir => {
            false
        }
    }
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
                out.push(other)
            }
        }
    }
    out
}

/// `path` with its deepest existing ancestor canonicalized: symlinks on the way are followed, and
/// the names that do not exist yet (a file to create) are kept as they are.
pub(crate) fn real(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut missing = vec![];
    loop {
        if let Ok(canonical) = dunce::canonicalize(&existing) {
            return missing
                .iter()
                .rev()
                .fold(canonical, |acc: PathBuf, name| acc.join(name));
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
