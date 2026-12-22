//! A file with one writer (ARCHITECTURE.md K8), kept so by the operating system for as long as the
//! writer has it open, however its process ends. Anyone may still read it.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The file at `path`, opened as `options` say, for its one writer; `None` while another has it, in
/// this process or another: here by a lock, which the system lets go with the file.
#[cfg(unix)]
pub fn open(options: &mut OpenOptions, path: &Path) -> io::Result<Option<File>> {
    use std::fs::TryLockError;
    let file = options.open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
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

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
