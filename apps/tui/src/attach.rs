//! What the person attaches to a message, on the interface's side: a file dragged in or pasted
//! as its path, or the clipboard's image (Ctrl+V), kept where it outlives its source. A picture
//! goes to the server as its path, which reads it for the model; any other file is named by its
//! path (`@`), and the agent reads it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum size of a pasted or dropped image copied into `~/.llx/pasted` (64 MiB).
const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
/// Monotonic counter so two files saved in the same millisecond never collide.
static SERIAL: AtomicU64 = AtomicU64::new(0);

/// Create `dir` private to the person (`0700` on Unix).
fn private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Open a fresh private file (`O_EXCL`, `0600` on Unix) under `dir`.
fn new_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// A file named in what the person typed or dropped in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Dropped {
    /// A picture: sent to the model as one.
    Image(PathBuf),
    /// Any other file or folder: named by its path, for the agent to read.
    File(PathBuf),
}

/// What `token` names, when it is a path that exists: as a terminal writes a dropped file
/// (quoted, its spaces escaped, or as a `file://` address) or as typed (`~/x`).
pub(crate) fn resolve(token: &str) -> Option<Dropped> {
    let token = token.trim();
    let unquoted = token
        .strip_prefix('\'')
        .and_then(|t| t.strip_suffix('\''))
        .or_else(|| token.strip_prefix('"').and_then(|t| t.strip_suffix('"')));
    // On Windows a backslash parts names; with `/` the agent's shell reads the path as it is too.
    let path = match cfg!(windows) {
        true => unquoted.unwrap_or(token).replace('\\', "/"),
        false => unquoted.map_or_else(|| unescape(token), str::to_string),
    };
    let path = match path.strip_prefix("file://") {
        Some(address) => {
            let named = unescaped(address.strip_prefix("localhost").unwrap_or(address));
            match named.strip_prefix('/') {
                // `file:///C:/x` is `C:/x`.
                Some(drive) if cfg!(windows) => drive.to_string(),
                Some(_) | None => named,
            }
        }
        None => path,
    };
    let path = match path.strip_prefix("~/") {
        Some(rest) => home()?.join(rest),
        None => PathBuf::from(&path),
    };
    if !path.is_absolute() || !path.exists() {
        return None;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let picture = [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    Some(if picture && path.is_file() {
        Dropped::Image(path)
    } else {
        Dropped::File(path)
    })
}

/// A shell word's backslash escapes undone: `a\ b` is `a b`.
fn unescape(word: &str) -> String {
    let mut out = String::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// The path an address names, its bytes no longer escaped: `my%20notes` is `my notes`. A `%` that
/// escapes nothing stays.
fn unescaped(address: &str) -> String {
    let mut bytes = Vec::with_capacity(address.len());
    let mut rest = address.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let digit = |at: usize| char::from(*after.get(at)?).to_digit(16);
        let escaped = digit(0).zip(digit(1)).filter(|_| first == b'%');
        let byte = escaped.and_then(|(high, low)| u8::try_from(high * 16 + low).ok());
        bytes.push(byte.unwrap_or(first));
        rest = match byte {
            Some(_) => after.get(2..).unwrap_or_default(),
            None => after,
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A copy of the picture at `path` under `dir`, so a file the system removes soon (a screenshot's
/// temporary file) is still there when the message is sent; the original when it cannot be made.
pub(crate) fn keep(path: &Path, dir: &Path) -> PathBuf {
    let Ok(meta) = std::fs::metadata(path) else {
        return path.to_path_buf();
    };
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return path.to_path_buf();
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let stamp = super::time::now_ms();
    let pid = std::process::id();
    let seq = SERIAL.fetch_add(1, Ordering::Relaxed);
    let copy = dir.join(format!("{stamp}-{pid}-{seq}-{name}"));
    if private_dir(dir).is_err() {
        return path.to_path_buf();
    }
    let Ok(mut src) = std::fs::File::open(path) else {
        return path.to_path_buf();
    };
    // Only remove `copy` on error after `new_private_file` succeeds so we never unlink a file
    // owned by another process (P3-02).
    let Ok(mut dst) = new_private_file(&copy) else {
        return path.to_path_buf();
    };
    match std::io::copy(&mut src, &mut dst).and_then(|_| dst.flush()) {
        Ok(()) => copy,
        Err(_) => {
            drop(dst);
            let _ = std::fs::remove_file(&copy);
            path.to_path_buf()
        }
    }
}

/// Where pictures the person pasted or dropped in are kept: beside the sessions, so they outlive
/// the files they came from. Never falls back to a relative path inside the workspace.
pub(crate) fn pasted_dir() -> PathBuf {
    match home() {
        Some(home) => home.join(".llx").join("pasted"),
        None => std::env::temp_dir().join(format!("llx-pasted-{}", std::process::id())),
    }
}

/// The person's home directory: `HOME`, or `USERPROFILE`, which Windows sets instead.
fn home() -> Option<PathBuf> {
    let set = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()));
    set.map(PathBuf::from)
}

/// What the clipboard held as the person pressed Ctrl-V: a picture, saved as this PNG, else text. A
/// terminal pastes text by itself, but for Windows' own console, which hands the key on.
pub(crate) type Pasted = (Option<PathBuf>, String);

/// The clipboard's picture, saved as a PNG under `dir`; why not when there is none.
#[cfg(target_os = "macos")]
pub(crate) fn clipboard(dir: &Path) -> Result<Pasted, String> {
    /// Writes the clipboard's PNG bytes into the POSIX path given in `argv[1]`.
    const SCRIPT: &str = "on run argv\n\
        set f to open for access POSIX file (item 1 of argv) with write permission\n\
        try\n\
            write (the clipboard as «class PNGf») to f\n\
            close access f\n\
        on error err\n\
            close access f\n\
            error err\n\
        end try\n\
    end run";
    private_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let stamp = super::time::now_ms();
    let pid = std::process::id();
    let seq = SERIAL.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("pasted-{stamp}-{pid}-{seq}.png"));
    // Pre-create privately (0600, O_EXCL) so the file is never world-readable or a symlink target.
    drop(new_private_file(&path).map_err(|error| format!("{}: {error}", path.display()))?);
    let mut osascript = std::process::Command::new("osascript");
    osascript.args(["-e", SCRIPT, "--"]).arg(&path);
    let ran = super::within::within(osascript, std::time::Duration::from_secs(5));
    match ran {
        Some(_) if path.metadata().is_ok_and(|m| m.len() > 0) => Ok((Some(path), String::new())),
        _ => {
            let _ = std::fs::remove_file(&path);
            Err("the clipboard holds no picture".into())
        }
    }
}

/// The clipboard's picture, saved as a PNG under `dir`, else its text; why not when it has neither.
#[cfg(windows)]
pub(crate) fn clipboard(dir: &Path) -> Result<Pasted, String> {
    /// Saves the picture where `LLX_PASTED` says, or prints the text as UTF-8.
    const SCRIPT: &str = "$picture = Get-Clipboard -Format Image; \
         if ($picture) { \
         $picture.Save($env:LLX_PASTED, [Drawing.Imaging.ImageFormat]::Png) } else { \
         [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); \
         [Console]::Out.Write((Get-Clipboard -Raw)) }";
    private_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let seq = SERIAL.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!(
        "pasted-{}-{}-{seq}.png",
        super::time::now_ms(),
        std::process::id()
    ));
    let mut powershell = std::process::Command::new("powershell");
    powershell
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("LLX_PASTED", &path);
    let printed = super::within::within(powershell, std::time::Duration::from_secs(10));
    if path.metadata().is_ok_and(|picture| picture.len() > 0) {
        return Ok((Some(path), String::new()));
    }
    let text = String::from_utf8(printed.unwrap_or_default()).unwrap_or_default();
    match text.is_empty() {
        true => Err("the clipboard holds no picture and no text".into()),
        false => Ok((None, text)),
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn clipboard(_: &Path) -> Result<Pasted, String> {
    Err("pasting a picture is not supported here yet: drag the file in instead".into())
}

#[cfg(test)]
#[path = "attach_tests.rs"]
mod tests;
