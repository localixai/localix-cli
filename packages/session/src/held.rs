//! A file with one writer (ARCHITECTURE.md K8), kept so by the operating system for as long as the
//! writer has it open, however its process ends. Anyone may still read it. On Unix, symlinks are
//! refused and the inode is verified against `symlink_metadata` after locking so an unlinked or
//! replaced file is never locked apart from its path.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

static LOCK_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Metadata written to `<id>.lock` (`0600`) while a process holds a session exclusively, so
/// another process trying to open it can show which PID and host own the lock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockOwner {
    pub pid: u32,
    pub host: String,
    pub started_at: u64,
}

impl LockOwner {
    pub(crate) fn current() -> Self {
        let host = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .ok()
            .filter(|h| !h.trim().is_empty())
            .or_else(|| {
                std::fs::read_to_string("/etc/hostname")
                    .ok()
                    .map(|h| h.trim().to_string())
                    .filter(|h| !h.is_empty())
            })
            .unwrap_or_else(|| "local".to_string());
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |dur| dur.as_secs());
        Self {
            pid: std::process::id(),
            host,
            started_at,
        }
    }
}

/// Whether `id` is a safe session filename stem (ASCII alphanumeric, `-`, or `_` only).
pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Sidecar path `<id>.lock` alongside `<id>.jsonl`.
pub(crate) fn lock_path(session_path: &Path) -> PathBuf {
    session_path.with_extension("lock")
}

/// Write the current process's lock owner metadata (`0600`, atomic temp + rename so a planted
/// symlink at `<id>.lock` is never followed or truncated).
pub(crate) fn write_owner(session_path: &Path) {
    let path = lock_path(session_path);
    let Some(dir) = path.parent() else {
        return;
    };
    let Ok(bytes) = serde_json::to_vec(&LockOwner::current()) else {
        return;
    };
    let seq = LOCK_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".lock.{}.{seq}.tmp", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let wrote = opts
        .open(&tmp)
        .and_then(|mut file| file.write_all(&bytes))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if wrote.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Read lock owner metadata from `<id>.lock`, if present, regular (not a symlink), and valid.
pub(crate) fn read_owner(session_path: &Path) -> Option<LockOwner> {
    let path = lock_path(session_path);
    if std::fs::symlink_metadata(&path)
        .ok()
        .is_none_or(|meta| !meta.is_file())
    {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Remove `<id>.lock` only if it still names the current process.
pub(crate) fn remove_owner(session_path: &Path) {
    if read_owner(session_path).is_some_and(|owner| owner.pid == std::process::id()) {
        let _ = std::fs::remove_file(lock_path(session_path));
    }
}

/// Whether another open handle currently holds an exclusive writer lock on `path`.
#[cfg(unix)]
pub(crate) fn is_locked(path: &Path) -> bool {
    if std::fs::symlink_metadata(path)
        .ok()
        .is_none_or(|meta| !meta.is_file())
    {
        return false;
    }
    let Ok(file) = File::open(path) else {
        return false;
    };
    matches!(
        file.try_lock_shared(),
        Err(std::fs::TryLockError::WouldBlock)
    )
}

/// As above on Windows: opening for write with `READ_AND_REMOVE` fails with sharing violation
/// when a writer already holds it.
#[cfg(windows)]
pub(crate) fn is_locked(path: &Path) -> bool {
    matches!(
        open(OpenOptions::new().read(true).write(true), path),
        Ok(None)
    )
}

/// Create `dir` private to the current user (`0700` on Unix) when it does not already exist;
/// never changes permissions of a pre-existing directory (such as an external `LLX_SESSIONS`).
pub(crate) fn private_dir(dir: &Path) -> io::Result<()> {
    create_dir_mode(dir, false)
}

/// Create or tighten an application-owned directory (e.g. `~/.llx/sessions`) to `0700` on Unix.
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    create_dir_mode(dir, true)
}

fn create_dir_mode(dir: &Path, tighten_existing: bool) -> io::Result<()> {
    let existed = dir.exists();
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    #[cfg(unix)]
    if !existed || tighten_existing {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let meta = std::fs::symlink_metadata(dir)?;
        if !meta.file_type().is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "session directory is not a real directory",
            ));
        }
        if meta.mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    let _ = (existed, tighten_existing);
    Ok(())
}

fn ignorable_sync(error: &io::Error, allow_denied: bool) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
    ) || (allow_denied && error.kind() == io::ErrorKind::PermissionDenied)
}

/// Flush file data to durable storage, tolerating network filesystems (e.g. macOS SMB/NFS)
/// that report `Unsupported` or `InvalidInput` for `F_FULLFSYNC` / `fsync`, while still
/// propagating real I/O errors such as `ENOSPC` or `EIO` (P3 #4).
pub fn sync_file(file: &File) -> io::Result<()> {
    match file.sync_data() {
        Err(error) if !ignorable_sync(&error, false) => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Sync parent directory metadata after creating a session file or renaming an immutable blob
/// so newly published directory entries survive power loss; tolerates filesystems that do not
/// support directory fsync (`InvalidInput`/`Unsupported`/`PermissionDenied`) while propagating
/// real I/O errors (P3 #4).
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    match File::open(dir).and_then(|handle| handle.sync_all()) {
        Err(error) if !ignorable_sync(&error, true) => return Err(error),
        Ok(()) | Err(_) => {}
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(dir)?;
    }
    Ok(())
}

/// Open an existing journal file for single-writer append + truncation.
pub(crate) fn open_journal(path: &Path, create: bool) -> io::Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    options.append(true);
    if create {
        options.create(true);
    }
    open(&mut options, path)
}

/// Exclusively create and lock a brand-new journal file (`create_new(true)`), refusing to mix
/// into a pre-existing file at `path`.
pub(crate) fn open_journal_new(path: &Path) -> io::Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    options.append(true);
    open(&mut options, path)
}

/// The file at `path`, opened as `options` say, for its one writer; `None` while another has it, in
/// this process or another: here by a lock, which the system lets go with the file. Symlinks and
/// non-regular files are refused before opening and re-checked via `symlink_metadata` after lock.
#[cfg(unix)]
pub fn open(options: &mut OpenOptions, path: &Path) -> io::Result<Option<File>> {
    use std::fs::TryLockError;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::time::Duration;
    options.mode(0o600);
    let (_tx, wait) = std::sync::mpsc::sync_channel::<()>(0);
    for attempt in 0..8 {
        if let Ok(existing) = std::fs::symlink_metadata(path)
            && !existing.is_file()
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "refusing to open symlink or non-regular session file",
            ));
        }
        let file = options.open(path)?;
        match file.try_lock() {
            Ok(()) => {
                let fd_meta = file.metadata()?;
                if !fd_meta.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "session path is not a regular file",
                    ));
                }
                if let Ok(path_meta) = std::fs::symlink_metadata(path)
                    && path_meta.is_file()
                    && fd_meta.dev() == path_meta.dev()
                    && fd_meta.ino() == path_meta.ino()
                {
                    if fd_meta.mode() & 0o077 != 0 {
                        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
                    }
                    return Ok(Some(file));
                }
                // File was unlinked or swapped before we locked it: retry.
            }
            Err(TryLockError::WouldBlock) if attempt < 4 => {
                let _ = wait.recv_timeout(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    Ok(None)
}

/// As above: a lock on Windows would keep readers out of the file too, so it is opened as one others
/// may read and remove, and not write.
#[cfg(windows)]
pub fn open(options: &mut OpenOptions, path: &Path) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    /// `FILE_SHARE_READ` and `FILE_SHARE_DELETE`.
    const READ_AND_REMOVE: u32 = 0x1 | 0x4;
    /// `ERROR_SHARING_VIOLATION`: another has it open, and shares no writing.
    const SHARED: i32 = 32;
    match options.share_mode(READ_AND_REMOVE).open(path) {
        Err(error) if error.raw_os_error() == Some(SHARED) => Ok(None),
        opened => opened.map(Some),
    }
}

/// The last byte of `file`, which holds one at least: a line's end, unless a crash cut the line
/// short. What is written after goes to the file's end still, as it is open to append.
pub fn last(mut file: &File) -> io::Result<u8> {
    let mut byte = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut byte)?;
    Ok(byte[0])
}

/// Truncate an incomplete trailing line left by a crash (bytes after the last `\n`) under the
/// writer's lock, so the next appended JSON line always starts cleanly.
pub(crate) fn truncate_tail(mut file: &File) -> io::Result<()> {
    let len = file.metadata()?.len();
    if len == 0 || last(file)? == b'\n' {
        return Ok(());
    }
    let mut pos = len;
    let mut buf = [0u8; 4096];
    while pos > 0 {
        let step = pos.min(buf.len() as u64);
        pos -= step;
        file.seek(SeekFrom::Start(pos))?;
        let slice = &mut buf[..usize::try_from(step).unwrap_or(0)];
        file.read_exact(slice)?;
        if let Some(at) = slice.iter().rposition(|&b| b == b'\n') {
            return file.set_len(pos + at as u64 + 1);
        }
    }
    file.set_len(0)
}

/// Slice of `raw` up to and including its last `\n`: the exact committed prefix retained by
/// [`truncate_tail`], so replay, export, index, and tail all agree on complete WAL lines.
pub(crate) fn complete_prefix(raw: &[u8]) -> &[u8] {
    match raw.iter().rposition(|&byte| byte == b'\n') {
        Some(last_nl) => &raw[..=last_nl],
        None => &[],
    }
}

/// Iterate all complete `\n`-terminated raw lines inside [`complete_prefix`] with their starting
/// byte offsets, stripping trailing `\r` so strict UTF-8 / JSON checks report exact offsets.
pub(crate) fn complete_raw_lines(raw: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let prefix = complete_prefix(raw);
    let mut offset = 0usize;
    prefix.split(|&byte| byte == b'\n').filter_map(move |line| {
        let start = offset;
        offset = offset.saturating_add(line.len()).saturating_add(1);
        if line.is_empty() {
            return None;
        }
        let trimmed = line.strip_suffix(b"\r").unwrap_or(line);
        (!trimmed.is_empty()).then_some((start, trimmed))
    })
}

/// Iterate all complete `\n`-terminated lines in `raw`, decoding each lossily (for display tail).
pub(crate) fn complete_lines(raw: &[u8]) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
    complete_raw_lines(raw).map(|(_, bytes)| String::from_utf8_lossy(bytes))
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
