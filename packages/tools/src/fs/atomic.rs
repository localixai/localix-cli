//! Writing a file whole or not at all: the content goes to a temporary file beside it, which then
//! replaces it in one rename. A reader (a build, a test watcher) never sees half a file, and a
//! failed write leaves the old one as it was. Approved multi-link files are verified and written
//! in place through a single pinned handle (`FileId`) without TOCTOU (P1-08).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Bytes of the file's name kept in a temporary name: a long name plus the suffix must still fit
/// in a directory entry (255 bytes on most systems).
const STEM: usize = 100;
/// Temporary names tried before giving up: each one taken is skipped, never opened.
const TRIES: usize = 16;

/// Stable filesystem identity of a regular file object across approval and write (P1-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileId {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(windows)]
    volume: u32,
    #[cfg(windows)]
    index_high: u32,
    #[cfg(windows)]
    index_low: u32,
}

/// Identity, link count, and read-only status read from a single open file descriptor.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FileInfo {
    pub(crate) id: FileId,
    pub(crate) linked: bool,
    pub(crate) readonly: bool,
}

/// Replace `path` with `content`, creating its parent directories; an existing file keeps its
/// permissions (an executable script stays executable).
///
/// A read-only file is refused: a rename needs only the directory's permission, and would replace
/// a file someone locked on purpose. A file with other hard links is written in place instead,
/// so every name keeps the new content.
///
/// Not synced to disk: the rename already makes the change atomic for readers, and a sync per
/// edit would cost more than a crash at that moment would.
pub(crate) fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    let expected = file_info(path).ok().filter(|i| i.linked).map(|i| i.id);
    write_checked(path, content, expected)
}

/// As [`write`], but only writes a multi-link file in place when `expected_in_place` matches the
/// [`FileId`] read from the SAME open file handle before truncating it (closing the multi-link
/// inode-swap TOCTOU window, P1-08). When `expected_in_place` is `None`, any existing multi-link
/// file is refused instead of truncating every link in place.
pub(crate) fn write_checked(
    path: &Path,
    content: &[u8],
    expected_in_place: Option<FileId>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent directory"))?;
    fs::create_dir_all(parent)?;
    if let Some(expected) = expected_in_place {
        return write_in_place_pinned(path, content, expected);
    }
    let meta = fs::metadata(path).ok();
    if meta
        .as_ref()
        .is_some_and(|meta| meta.permissions().readonly())
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "it is read-only",
        ));
    }
    if file_info(path).is_ok_and(|info| info.linked) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "it gained hard links since approval",
        ));
    }
    let (temporary, mut file) = create(|| temporary(path))?;
    let written = (|| {
        file.write_all(content)?;
        drop(file);
        if let Some(meta) = meta {
            fs::set_permissions(&temporary, meta.permissions())?;
        }
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Open `path` without following symlinks and without truncating, verify its [`FileId`],
/// link-count, and writable status on THAT open handle, and only then truncate and write through
/// the same handle.
fn write_in_place_pinned(path: &Path, content: &[u8], expected: FileId) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NOFOLLOW);
    let mut file = opts.open(path)?;
    let info = file_info_handle(&file)?;
    if info.readonly {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "it is read-only",
        ));
    }
    if !info.linked || info.id != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "hard-linked file changed identity since approval",
        ));
    }
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(content)
}

/// Read [`FileInfo`] for `path` through an open handle (refusing symlinks on Unix).
pub(crate) fn file_info(path: &Path) -> io::Result<FileInfo> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NOFOLLOW);
    let file = opts.open(path)?;
    file_info_handle(&file)
}

#[cfg(unix)]
fn file_info_handle(file: &File) -> io::Result<FileInfo> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(FileInfo {
        id: FileId {
            dev: meta.dev(),
            ino: meta.ino(),
        },
        linked: meta.nlink() > 1,
        readonly: meta.permissions().readonly(),
    })
}

#[cfg(windows)]
fn file_info_handle(file: &File) -> io::Result<FileInfo> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let meta = file.metadata()?;
    let mut held = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for the call, which writes only `held`.
    let read = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut held) };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(FileInfo {
        id: FileId {
            volume: held.dwVolumeSerialNumber,
            index_high: held.nFileIndexHigh,
            index_low: held.nFileIndexLow,
        },
        linked: held.nNumberOfLinks > 1,
        readonly: meta.permissions().readonly(),
    })
}

/// A new temporary file at the first free name `next` gives. Each name is created, never opened
/// as found: a file or a symlink already there (planted by a checkout, left by a command) is
/// skipped, so the write can never land on whatever it points to. The names are passed in so a
/// test knows them: the counter behind [`temporary`] is shared by every write in the process.
fn create(mut next: impl FnMut() -> PathBuf) -> io::Result<(PathBuf, File)> {
    let mut last = None;
    for _ in 0..TRIES {
        let temporary = next();
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("no temporary name was free")))
}

/// A name beside `path` that no other write uses: the process and a counter tell writes apart.
fn temporary(path: &Path) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut end = name.len().min(STEM);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    path.with_file_name(format!(
        ".{}.{}-{}.tmp",
        name.get(..end).unwrap_or_default(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
#[path = "atomic_tests.rs"]
mod tests;
