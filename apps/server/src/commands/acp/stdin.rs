//! The connection's input, read by a thread that must end when the connection does, while the client
//! may hold its end open and write nothing more.

use std::fs::File;
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

/// This process's stdin, at its end once `done` says so.
pub(super) struct Stdin {
    stdin: File,
    done: Arc<AtomicBool>,
}

impl Stdin {
    pub(super) fn open(done: Arc<AtomicBool>) -> io::Result<Self> {
        #[cfg(unix)]
        let stdin = std::os::fd::AsFd::as_fd(&io::stdin()).try_clone_to_owned()?;
        #[cfg(windows)]
        let stdin = std::os::windows::io::AsHandle::as_handle(&io::stdin()).try_clone_to_owned()?;
        Ok(Self {
            stdin: File::from(stdin),
            done,
        })
    }
}

/// It waits in short polls, and so sees `done` by itself.
#[cfg(unix)]
impl Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut fd = libc::pollfd {
            fd: std::os::fd::AsRawFd::as_raw_fd(&self.stdin),
            events: libc::POLLIN,
            revents: 0,
        };
        while !self.done.load(Ordering::Acquire) {
            // SAFETY: fd holds one live descriptor; poll only reads and updates that entry.
            let ready = unsafe { libc::poll(&raw mut fd, 1, 200) };
            if ready > 0 {
                return self.stdin.read(buf);
            }
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
        Ok(0)
    }
}

#[cfg(unix)]
pub(super) fn wake(_reader: &JoinHandle<()>) {}

/// Windows has no such wait on a pipe: it reads, until [`wake`] ends the read.
#[cfg(windows)]
impl Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done.load(Ordering::Acquire) {
            return Ok(0);
        }
        match self.stdin.read(buf) {
            Err(_) if self.done.load(Ordering::Acquire) => Ok(0),
            read => read,
        }
    }
}

/// End the read `reader` waits in, once `done` is said: again until the thread is over, as one
/// that had not begun is not ended.
#[cfg(windows)]
pub(super) fn wake(reader: &JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    while !reader.is_finished() {
        // SAFETY: the thread's handle is open while it is borrowed; only its own read is ended.
        unsafe { CancelSynchronousIo(reader.as_raw_handle()) };
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
}
