//! The connection's input, read by a thread that must end when the connection does, while the client
//! may hold its end open and write nothing more.

use std::fs::File;
use std::io::{self, Read};
#[cfg(windows)]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

/// What the connection holds to end the read ([`wake`]), and what the read sees of it: a pipe's two
/// ends, waited on beside stdin; on Windows, which has no such wait, a flag.
#[cfg(unix)]
pub(super) type Stop = io::PipeWriter;
#[cfg(unix)]
type Stopped = io::PipeReader;
#[cfg(windows)]
pub(super) type Stop = Arc<AtomicBool>;
#[cfg(windows)]
type Stopped = Stop;

/// This process's stdin, at its end once its [`Stop`] says so.
pub(super) struct Stdin {
    stdin: File,
    stopped: Stopped,
}

impl Stdin {
    pub(super) fn open() -> io::Result<(Self, Stop)> {
        #[cfg(unix)]
        let stdin = std::os::fd::AsFd::as_fd(&io::stdin()).try_clone_to_owned()?;
        #[cfg(unix)]
        let (stopped, stop) = io::pipe()?;
        #[cfg(windows)]
        let stdin = std::os::windows::io::AsHandle::as_handle(&io::stdin()).try_clone_to_owned()?;
        #[cfg(windows)]
        let stop = Stop::default();
        #[cfg(windows)]
        let stopped = Arc::clone(&stop);
        let stdin = File::from(stdin);
        Ok((Self { stdin, stopped }, stop))
    }
}

/// It waits for either, and looks at the stop first.
#[cfg(unix)]
impl Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut fds = [
            std::os::fd::AsRawFd::as_raw_fd(&self.stopped),
            std::os::fd::AsRawFd::as_raw_fd(&self.stdin),
        ]
        .map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: fds holds two live descriptors; poll only reads and updates those entries.
        while unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        match fds[0].revents {
            0 => self.stdin.read(buf),
            _ => Ok(0),
        }
    }
}

/// End the read `_reader` waits in, or its next one: the pipe closes.
#[cfg(unix)]
pub(super) fn wake(stop: Stop, _reader: &JoinHandle<()>) {
    drop(stop);
}

/// Windows has no such wait on a pipe: it reads, until [`wake`] ends the read.
#[cfg(windows)]
impl Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stopped.load(Ordering::Acquire) {
            return Ok(0);
        }
        match self.stdin.read(buf) {
            Err(_) if self.stopped.load(Ordering::Acquire) => Ok(0),
            read => read,
        }
    }
}

/// End the read `reader` waits in: again until the thread is over, as one that had not begun is not
/// ended.
#[cfg(windows)]
pub(super) fn wake(stop: Stop, reader: &JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    stop.store(true, Ordering::Release);
    drop(stop);
    while !reader.is_finished() {
        // SAFETY: the thread's handle is open while it is borrowed; only its own read is ended.
        unsafe { CancelSynchronousIo(reader.as_raw_handle()) };
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
}
