//! A folder's access list on Windows: this user alone, everything allowed, inherited by all that is
//! made in the folder and by nothing taken from above it. It is written in the system's own text for
//! one (`D:P(A;OICI;FA;;;<user>)`) and read by the system, so none is put together by hand.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetTokenInformation, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Give the folder `path` the list, and what is in it with it, unless it has one of its own (the
/// person may have written another).
pub(super) fn protect(path: &Path) -> io::Result<()> {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if protected(&name)? {
        return Ok(());
    }
    let wanted = Given::text(&format!("D:P(A;OICI;FA;;;{})", user()?))?;
    let (mut present, mut defaulted, mut list) = (0, 0, ptr::null_mut::<ACL>());
    // SAFETY: the descriptor is valid while `wanted` lives; the list points into it.
    done(unsafe {
        GetSecurityDescriptorDacl(
            wanted.0,
            &raw mut present,
            &raw mut list,
            &raw mut defaulted,
        )
    })?;
    // SAFETY: `name` ends in a nul, and the list lives in `wanted`.
    let said = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            list,
            ptr::null(),
        )
    };
    answered(said)
}

/// Whether the folder `name` (ended by a nul) takes nothing of its list from above it.
pub(super) fn protected(name: &[u16]) -> io::Result<bool> {
    let mut held = Given(ptr::null_mut());
    // SAFETY: `name` ends in a nul; the descriptor written is freed by `held`.
    answered(unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &raw mut held.0,
        )
    })?;
    let (mut control, mut revision) = (0, 0);
    // SAFETY: the descriptor is valid while `held` lives.
    done(unsafe { GetSecurityDescriptorControl(held.0, &raw mut control, &raw mut revision) })?;
    Ok(control & SE_DACL_PROTECTED != 0)
}

/// The user this process runs as, by their security id: `S-1-5-21-...`.
fn user() -> io::Result<String> {
    let mut token = ptr::null_mut();
    // SAFETY: this process's own pseudo-handle, always open.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `token` is written with a new handle on success.
    done(unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) })?;
    // SAFETY: the handle is new, and owned from here.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // The record and the id after it: an id takes 68 bytes at most; `u64` for its alignment.
    let mut record = [0_u64; 32];
    let room = u32::try_from(size_of_val(&record)).unwrap_or(0);
    let mut size = 0;
    // SAFETY: `record` holds `room` writable bytes, aligned as a `TOKEN_USER` is.
    done(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            record.as_mut_ptr().cast(),
            room,
            &raw mut size,
        )
    })?;
    // SAFETY: the system wrote a `TOKEN_USER` there, whose id points into `record`.
    let id = unsafe { (*record.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text = ptr::null_mut();
    // SAFETY: the id is valid while `record` is; the text is freed by `Given`.
    done(unsafe { ConvertSidToStringSidW(id, &raw mut text) })?;
    let text = Given(text.cast());
    Ok(text.read())
}

/// Memory the system gave with a call, freed as it asks.
struct Given(PSECURITY_DESCRIPTOR);

impl Given {
    /// The descriptor `text` describes.
    fn text(text: &str) -> io::Result<Self> {
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut made = Self(ptr::null_mut());
        // SAFETY: `text` ends in a nul; what is written is freed by `made`.
        done(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &raw mut made.0,
                ptr::null_mut(),
            )
        })?;
        Ok(made)
    }

    /// The text it holds, which ends in a nul.
    fn read(&self) -> String {
        let start = self.0.cast::<u16>().cast_const();
        let mut units = vec![];
        loop {
            // SAFETY: the system's text goes on to its nul, which was not met yet.
            let at = unsafe { start.add(units.len()) };
            // SAFETY: as above.
            match unsafe { at.read() } {
                0 => return String::from_utf16_lossy(&units),
                unit => units.push(unit),
            }
        }
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        // SAFETY: the system's own memory, or null, which it passes over; freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// A call that says it failed with 0.
fn done(said: i32) -> io::Result<()> {
    match said {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// A call that answers with its error.
fn answered(said: u32) -> io::Result<()> {
    match said {
        ERROR_SUCCESS => Ok(()),
        error => Err(io::Error::from_raw_os_error(error.cast_signed())),
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
