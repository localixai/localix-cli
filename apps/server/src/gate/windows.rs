//! Windows' console, `CONIN$` and `CONOUT$`: opened, and a line read from it, which Ctrl-C ends.

use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::{
    FlushConsoleInputBuffer, GetConsoleMode, GetConsoleWindow, ReadConsoleW, WriteConsoleW,
};

use crate::interrupt;

/// The longest line read: an answer, with why when it is no.
const LINE: usize = 4096;

/// Whether there is a console the person sees. Most programs have one that nobody does (a service,
/// a CI job, one an editor starts, or Git's own window, a terminal of pipes), where a question would
/// wait for ever: so one of the standard streams must be on it, and it must have a window.
pub(super) fn available() -> bool {
    let (input, output, errors) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    // SAFETY: it only reads which window the console has.
    let window = unsafe { GetConsoleWindow() };
    !window.is_null() && (console(&input) || console(&output) || console(&errors))
}

fn console(of: &impl AsRawHandle) -> bool {
    let mut mode = 0;
    // SAFETY: the handle is open while it is borrowed; the call writes only `mode`.
    unsafe { GetConsoleMode(of.as_raw_handle(), &raw mut mode) != 0 }
}

fn open(name: &str) -> Option<File> {
    let file = OpenOptions::new().read(true).write(true).open(name).ok()?;
    console(&file).then_some(file)
}

/// The console's text is UTF-16 by these calls, whatever code page it is set to.
pub(super) fn ask(question: &str) -> Option<String> {
    if !available() {
        return None;
    }
    let (input, output) = (open("CONIN$")?, open("CONOUT$")?);
    // What was typed before the question was shown must not answer it.
    // SAFETY: the handle is open for the call, which only drops the console's waiting input.
    unsafe { FlushConsoleInputBuffer(input.as_raw_handle()) };
    let shown: Vec<u16> = question.encode_utf16().collect();
    // In parts: an old console takes no more than 64 KB at once.
    for part in shown.chunks(8192) {
        let (length, mut written) = (u32::try_from(part.len()).unwrap_or(0), 0);
        // SAFETY: `part` holds `length` units and lives through the call, which writes `written`.
        let wrote = unsafe {
            WriteConsoleW(
                output.as_raw_handle(),
                part.as_ptr(),
                length,
                &raw mut written,
                ptr::null(),
            )
        };
        if wrote == 0 {
            return None;
        }
    }
    let mut line = [0_u16; LINE];
    let mut read = 0;
    // SAFETY: `line` has room for the units asked for, and lives through the call, as `read` does.
    let took = unsafe {
        ReadConsoleW(
            input.as_raw_handle(),
            line.as_mut_ptr().cast(),
            u32::try_from(LINE).unwrap_or(0),
            &raw mut read,
            ptr::null(),
        )
    };
    let typed = line.get(..usize::try_from(read).unwrap_or(0))?;
    if took != 0 && !typed.is_empty() {
        return Some(String::from_utf16_lossy(typed));
    }
    // Ctrl-C ended the read. Its event comes on a thread of its own, maybe a moment later: waited
    // for, so the refusal says the person stopped the task, not that no one answered.
    let end = Instant::now() + Duration::from_millis(300);
    while !interrupt::PROCESS.stopping() && Instant::now() < end {
        std::thread::park_timeout(Duration::from_millis(10));
    }
    None
}
