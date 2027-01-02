//! The files of a patch as it found them on disk and as it leaves them: each read once, the first
//! time the patch names it, read again before anything is written, then written whole, or every
//! one put back as it was. A symlink the patch deletes or moves is the link itself, never what it
//! points at.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use contracts::tool::ToolError;

use super::NAME;
use crate::fs::atomic;
use crate::workspace::{Workspace, followed};

/// A file as the patch sees it.
pub(super) struct File {
    pub(super) path: PathBuf,
    pub(super) shown: String,
    /// Where the symlink at `path` points, when the patch deletes or moves the link itself: its
    /// `now` holds no bytes of it, only that it is there, or what a move read through it.
    pub(super) link: Option<PathBuf>,
    /// Whether the file had extra hard links when loaded (and therefore when the gate checked it):
    /// only an approved multi-link file with matching [`Self::file_id`] may be written in place.
    pub(super) linked: bool,
    /// Stable filesystem identity when loaded, pinning in-place multi-link writes to the approved
    /// inode/file object (P1-08).
    pub(super) file_id: Option<atomic::FileId>,
    /// What is on disk, until the patch writes it; of a link, what a move read through it.
    pub(super) disk: Option<Vec<u8>>,
    /// What the hunks so far leave: `None` when there is no such file.
    pub(super) now: Option<Vec<u8>>,
}

/// The file `name`, read from disk the first time the patch names it.
pub(super) fn load<'a>(
    workspace: &Workspace,
    files: &'a mut Vec<File>,
    name: &str,
) -> Result<&'a mut File, ToolError> {
    let path = resolved(workspace, files, name)?;
    entry(workspace, files, path)
}

/// Where `name` is for the patch: where a link it took was, else where a write lands.
fn resolved(workspace: &Workspace, files: &[File], name: &str) -> Result<PathBuf, ToolError> {
    match unlinked(workspace, files, name) {
        Some(place) => Ok(place),
        None => workspace.writable(name),
    }
}

/// The file at `path`, read from disk the first time the patch reaches it.
fn entry<'a>(
    workspace: &Workspace,
    files: &'a mut Vec<File>,
    path: PathBuf,
) -> Result<&'a mut File, ToolError> {
    if let Some(index) = files.iter().position(|file| file.path == path) {
        return Ok(&mut files[index]);
    }
    let shown = workspace.shown(&path);
    // A FIFO or a device would block the read, or never end it.
    let meta = fs::metadata(&path).ok();
    if let Some(meta) = meta.as_ref().filter(|meta| !meta.is_file()) {
        let what = match meta.is_dir() {
            true => "a directory",
            false => "not a regular file",
        };
        return Err(ToolError::Failed(format!(
            "{shown} is {what}: {NAME} changes files"
        )));
    }
    let info = atomic::file_info(&path).ok();
    let linked = info.is_some_and(|info| info.linked);
    let file_id = info.map(|info| info.id);
    let disk = contents(&path, &shown)?;
    let index = files.len();
    files.push(File {
        path,
        shown,
        link: None,
        linked,
        file_id,
        now: disk.clone(),
        disk,
    });
    Ok(&mut files[index])
}

/// The file `*** Delete File: name` removes: the link itself when `name` is a symlink (to a
/// file, a directory or nothing), as `rm` takes it; else the file, as [`load`] has it.
pub(super) fn deleted<'a>(
    workspace: &Workspace,
    files: &'a mut Vec<File>,
    name: &str,
) -> Result<&'a mut File, ToolError> {
    let place = workspace.removable(name)?;
    let Ok(target) = fs::read_link(&place) else {
        return load(workspace, files, name);
    };
    if let Some(index) = files.iter().position(|file| file.path == place) {
        return Ok(&mut files[index]);
    }
    let index = files.len();
    files.push(File {
        shown: workspace.shown(&place),
        path: place,
        link: Some(target),
        linked: false,
        file_id: None,
        disk: None,
        now: Some(vec![]),
    });
    Ok(&mut files[index])
}

/// The file `*** Update File: name` with `*** Move to: to` takes away: the symlink itself when
/// `name` is one, as `mv` takes it, holding what it points at as the hunks before leave
/// it (read as any file may be, out of the workspace too, never the app's own), which stays as it
/// is; with where the link points, for the gate. Else, and when `to` is the file the link points
/// at (an update in place), the file, as [`load`] has it.
pub(super) fn moved<'a>(
    workspace: &Workspace,
    files: &'a mut Vec<File>,
    name: &str,
    to: &str,
) -> Result<(&'a mut File, Option<PathBuf>), ToolError> {
    let place = workspace.removable(name)?;
    let taken = (files.iter()).any(|file| file.link.is_some() && file.path == place);
    let target = match fs::read_link(&place) {
        Ok(target) if !taken => target,
        _ => return Ok((load(workspace, files, name)?, None)),
    };
    let through = followed(&workspace.readable(name)?)?;
    if resolved(workspace, files, to)? == through {
        return Ok((load(workspace, files, name)?, None));
    }
    let read = entry(workspace, files, through)?;
    let (disk, now) = (read.disk.clone(), read.now.clone());
    let index = files.len();
    files.push(File {
        shown: workspace.shown(&place),
        path: place,
        link: Some(target.clone()),
        linked: false,
        file_id: None,
        disk,
        now,
    });
    Ok((&mut files[index], Some(target)))
}

/// Where the link `name` was, when the patch deleted or moved it: the name is that place now, as
/// it is after `rm` or `mv`, not what the link pointed at.
fn unlinked(workspace: &Workspace, files: &[File], name: &str) -> Option<PathBuf> {
    if !files.iter().any(|file| file.link.is_some()) {
        return None;
    }
    let place = workspace.removable(name).ok()?;
    (files.iter())
        .any(|file| file.link.is_some() && file.path == place)
        .then_some(place)
}

/// The files the patch changes: their bytes, or a link that goes.
pub(super) fn changed(files: &[File]) -> Vec<&File> {
    (files.iter())
        .filter(|file| file.link.is_some() || file.now != file.disk)
        .collect()
}

/// Fail when the file is no longer what the patch was worked out from: the approval can take
/// minutes, and an editor, a formatter or the person may change the file meanwhile. Their change
/// is kept, and the model reads the file again. Its place is looked at again too: a command in the
/// background may have put a link where the file or a folder on its way was, and a write by the path
/// would follow it out of the workspace. A swap between this look and the write is not seen.
pub(super) fn unchanged(file: &File) -> Result<(), ToolError> {
    // As it was found: a link taken itself is at its folder's real place, any other file at its own.
    let found = match &file.link {
        Some(_) => file.path.parent().unwrap_or(&file.path),
        None => &file.path,
    };
    if followed(found)? != found {
        return Err(ToolError::Failed(format!(
            "{} leads elsewhere now: a link took its place, or a folder's on its way, while \
             waiting for approval",
            file.shown
        )));
    }
    let same = match &file.link {
        // A moved link's content, read through it, is what its new file is made of.
        Some(target) => {
            fs::read_link(&file.path).is_ok_and(|now| now == *target)
                && (file.disk.is_none()
                    || contents(&file.path, &file.shown)?.as_deref() == file.disk.as_deref())
        }
        None => {
            let now_info = atomic::file_info(&file.path).ok();
            let now_linked = now_info.is_some_and(|info| info.linked);
            if now_linked != file.linked {
                return Err(ToolError::Failed(format!(
                    "{} changed its hard links while waiting for approval: read it again",
                    file.shown
                )));
            }
            if file.linked && now_info.map(|info| info.id) != file.file_id {
                return Err(ToolError::Failed(format!(
                    "{} changed its identity while waiting for approval: read it again",
                    file.shown
                )));
            }
            contents(&file.path, &file.shown)?.as_deref() == file.disk.as_deref()
        }
    };
    if same {
        return Ok(());
    }
    Err(ToolError::Failed(format!(
        "{} changed while waiting for approval: read it again",
        file.shown
    )))
}

/// The writes of `changed` first, then its deletions, so a move that fails halfway keeps its
/// source. A failure puts back every file already written (and any in-place hard-linked file that
/// failed after opening); returns `(error, rollback_failed)` so the caller never falsely claims
/// "No file was changed." if rollback itself failed (P1-08).
pub(super) fn write(changed: &[&File]) -> Result<(), (ToolError, bool)> {
    let (written, removed): (Vec<&File>, Vec<&File>) =
        changed.iter().copied().partition(|file| file.now.is_some());
    let mut done: Vec<&File> = vec![];
    for file in written.into_iter().chain(removed) {
        if let Err(error) = put(file) {
            let mut rollback_failed = false;
            if file.linked && file.link.is_none() && file.disk.is_some() && put_back(file).is_err()
            {
                rollback_failed = true;
            }
            for back in done {
                if put_back(back).is_err() {
                    rollback_failed = true;
                }
            }
            return Err((
                ToolError::Failed(format!("{} could not be written: {error}", file.shown)),
                rollback_failed,
            ));
        }
        done.push(file);
    }
    Ok(())
}

/// `file` as the patch leaves it: its bytes, or no file. A link the patch deleted goes first, so
/// what takes its place is never written through it, and comes back when that cannot be written.
fn put(file: &File) -> io::Result<()> {
    let pinned = file.linked.then_some(file.file_id).flatten();
    match (&file.link, &file.now) {
        (Some(_), None) => unlink(&file.path),
        (None, None) => fs::remove_file(&file.path),
        (None, Some(bytes)) => atomic::write_checked(&file.path, bytes, pinned),
        (Some(_), Some(bytes)) => {
            unlink(&file.path)?;
            atomic::write_checked(&file.path, bytes, None).inspect_err(|_| {
                let _ = put_back(file);
            })
        }
    }
}

/// `file` as it was on disk: its bytes, no file, or the link it was.
fn put_back(file: &File) -> io::Result<()> {
    let pinned = file.linked.then_some(file.file_id).flatten();
    match (&file.link, &file.disk) {
        (Some(target), _) => {
            // What the patch put in its place, if anything.
            let _ = fs::remove_file(&file.path);
            symlink(target, &file.path)
        }
        (None, Some(bytes)) => atomic::write_checked(&file.path, bytes, pinned),
        (None, None) => fs::remove_file(&file.path),
    }
}

/// The symlink at `path` removed, not what it points at.
fn unlink(path: &Path) -> io::Result<()> {
    let removed = fs::remove_file(path);
    // On Windows a link to a folder is removed as a folder is.
    #[cfg(windows)]
    let removed = removed.or_else(|_| fs::remove_dir(path));
    removed
}

/// A symlink to `target` made at `path`.
#[cfg(unix)]
fn symlink(target: &Path, path: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, path)
}

/// As above: on Windows a link to a folder is of another kind.
#[cfg(windows)]
fn symlink(target: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    match path.parent().is_some_and(|dir| dir.join(target).is_dir()) {
        true => symlink_dir(target, path),
        false => symlink_file(target, path),
    }
}

/// The file's bytes, or `None` when there is no file yet.
fn contents(path: &Path, shown: &str) -> Result<Option<Vec<u8>>, ToolError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(ToolError::Failed(format!(
            "{shown} could not be read: {error}"
        ))),
    }
}
