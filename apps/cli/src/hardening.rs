//! The binary's (D7): what the process does once, at its start, to keep what it holds from the
//! other processes of the same user: the provider's key is in its environment, and a command the
//! agent runs is such a process.

/// Disable core dumps on Unix (so a crash never writes keys/tokens to disk), mark the process
/// non-dumpable on Linux (`/proc/<pid>/environ` and `/proc/<pid>/mem` become root-only), and
/// refuse debugger attachment on release macOS builds (`PT_DENY_ATTACH`).
#[cfg(unix)]
pub(crate) fn private() {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // Lower only the soft limit so child commands can still opt back in if needed while llx
    // itself never dumps core.
    // SAFETY: `current` is a valid `rlimit` out-pointer for `RLIMIT_CORE`.
    if unsafe { libc::getrlimit(libc::RLIMIT_CORE, &raw mut current) } == 0 {
        current.rlim_cur = 0;
        // SAFETY: `current` is a valid `rlimit` struct for `RLIMIT_CORE`.
        unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raw const current) };
    }
    #[cfg(target_os = "linux")]
    // SAFETY: prctl(PR_SET_DUMPABLE, 0) takes plain integers and clears this process's flag.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
    #[cfg(all(target_os = "macos", not(debug_assertions)))]
    // SAFETY: PT_DENY_ATTACH prevents non-root debuggers from attaching to this process.
    unsafe {
        libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0);
    }
}

#[cfg(not(unix))]
pub(crate) fn private() {}
