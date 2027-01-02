//! Windows' console events: Ctrl-C and Ctrl-Break, and the console closing, the person signing out or
//! the system shutting down, after which the process has a few seconds. Each comes on a thread of
//! its own, free to do what any thread does.

use std::io::Write;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::core::BOOL;

use super::{NOTE, PROCESS, last};

/// How long a task stopped by the console's closing has to end and be saved: Windows ends the
/// process five seconds after it said so.
const LEFT: Duration = Duration::from_secs(4);

/// Every command is killed first, then the process ends at once, whatever its other threads do.
pub(super) fn quit_now() -> ! {
    last();
    // SAFETY: this process's own pseudo-handle, always open.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: it ends this process and touches nothing else.
    unsafe { TerminateProcess(process, crate::exit::INTERRUPTED.cast_unsigned()) };
    // Not reached: a process may always end itself.
    loop {
        std::thread::park();
    }
}

/// Handle the console's events for the rest of the process.
pub(super) fn install() {
    // SAFETY: the handler is a function of this program, and may run on any thread.
    unsafe { SetConsoleCtrlHandler(Some(on_event), 1) };
}

/// Whether the event was handled: each is.
unsafe extern "system" fn on_event(event: u32) -> BOOL {
    let ctrl = matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT);
    let quits = match ctrl {
        true => PROCESS.stop(),
        false => PROCESS.terminate(),
    };
    if ctrl && !quits {
        if !super::is_quiet() {
            let _ = std::io::stderr().write_all(NOTE);
        }
        return 1;
    }
    // The console is going: the main thread ends the process once its task has ended, and this one
    // does when that takes too long. The wait may end early, so it looks at the time again.
    let end = Instant::now() + LEFT;
    while !quits && Instant::now() < end {
        std::thread::park_timeout(end.saturating_duration_since(Instant::now()));
    }
    quit_now()
}
