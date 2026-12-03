//! Where a plugin's files are (§4.1): a path it supplies is used only where it resolves, links
//! followed, inside the plugin's root; a command is one token, a bare name or `./`-relative.

use std::path::{Component, Path, PathBuf};

/// What a fixed location must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Folder,
}

/// The fixed location `rel` of the plugin at `root` (filesystem-resolved): `Ok(None)` when
/// nothing is there, its resolved path when it is a `kind` inside the root, else why not.
pub(crate) fn fixed(root: &Path, rel: &str, kind: Kind) -> Result<Option<PathBuf>, String> {
    let path = root.join(rel);
    if std::fs::symlink_metadata(&path).is_err() {
        return Ok(None);
    }
    let real = inside(root, &path).ok_or_else(|| format!("{rel} resolves outside the plugin"))?;
    let meta = std::fs::metadata(&real).map_err(|error| format!("{rel}: {error}"))?;
    match kind {
        Kind::File if meta.is_file() => Ok(Some(real)),
        Kind::Folder if meta.is_dir() => Ok(Some(real)),
        Kind::File => Err(format!("{rel} is not a file")),
        Kind::Folder => Err(format!("{rel} is not a folder")),
    }
}

/// `path`, filesystem-resolved, when it resolves inside `root`; a path that does not exist (yet)
/// is resolved as far as it does, the rest taken as written.
pub(crate) fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let real = resolved(path);
    real.starts_with(root).then_some(real)
}

/// `path` with every link resolved; what does not exist is folded as written (`..` included).
fn resolved(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    let lexical = folded(path);
    let mut existing = lexical.as_path();
    let mut rest = vec![];
    while let Some(parent) = existing.parent() {
        if let Some(name) = existing.file_name() {
            rest.push(name.to_os_string());
        }
        existing = parent;
        if let Ok(real) = std::fs::canonicalize(existing) {
            return rest.iter().rev().fold(real, |path, name| path.join(name));
        }
    }
    lexical
}

/// `path` with `.` and `..` folded, as written.
fn folded(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => out.push(part),
        }
    }
    out
}

/// What a server or a handler runs: found on the executable search path, or a file of the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// A bare name, found as the system finds programs.
    Bare(String),
    /// A file of the plugin, filesystem-resolved inside its root.
    At(PathBuf),
}

/// `command` of the plugin at `root`: a bare executable name, or a `./` path that stays inside
/// the root (§4.1, §7.2.1, §7.3.1); never split, never expanded.
pub(crate) fn program(root: &Path, command: &str) -> Result<Program, String> {
    if let Some(rel) = command.strip_prefix("./") {
        return inside(root, &root.join(rel))
            .map(Program::At)
            .ok_or_else(|| format!("its command {command} resolves outside the plugin"));
    }
    let bare = !command.is_empty() && !command.contains(['/', '\\']) && command != "..";
    match bare {
        true => Ok(Program::Bare(command.into())),
        false => Err(format!(
            "its command {command} is neither a bare name nor a path starting with ./"
        )),
    }
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
