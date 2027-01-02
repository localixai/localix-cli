//! Content-addressed blob storage beside sessions (`<dir>/blobs/<sha256>`, mode `0600` in a `0700`
//! directory) so large tool outputs and base64 images are stored once without bloating JSONL logs.

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::chat::Message;
use contracts::tool::{Image, Media, Seen};
use sha2::{Digest, Sha256};

use crate::held;

/// Strings larger than this are externalized into `blobs/<sha256>`.
const THRESHOLD: usize = 16 * 1024;
/// Prefix inside a serialized message field pointing to a stored blob by its hex SHA-256.
const PREFIX: &str = "\u{0}llx-blob:";
/// Prefix escaping a literal string that begins with [`PREFIX`] or [`ESCAPED_LIT`] so user or
/// tool payloads can never spoof a blob reference or trigger unrelated blob exports.
const ESCAPED_LIT: &str = "\u{0}llx-lit:";
/// Monotonic counter for unique atomic temp files beside a blob.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Copy `message` with oversized string/media payloads stored once in `dir/blobs/<sha256>`.
pub(crate) fn externalize(dir: &Path, message: &Message) -> Message {
    match message {
        Message::System(text) => Message::System(put_if_large(dir, text)),
        Message::User(text) => Message::User(put_if_large(dir, text)),
        Message::Assistant {
            text,
            calls,
            carried,
        } => Message::Assistant {
            text: text.as_ref().map(|t| put_if_large(dir, t)),
            calls: calls.clone(),
            carried: carried.clone(),
        },
        Message::ToolResult {
            id,
            content,
            seen,
            failed,
        } => Message::ToolResult {
            id: id.clone(),
            content: put_if_large(dir, content),
            seen: seen.iter().map(|s| externalize_seen(dir, s)).collect(),
            failed: *failed,
        },
        Message::Image { caption, image } => Message::Image {
            caption: caption.clone(),
            image: Image {
                media_type: image.media_type.clone(),
                data: put_if_large(dir, &image.data),
                width: image.width,
                height: image.height,
            },
        },
    }
}

/// Resolve any blob references in `message` back from `dir/blobs/<sha256>`.
pub(crate) fn hydrate(dir: &Path, message: &mut Message) {
    match message {
        Message::System(text) | Message::User(text) => resolve_in_place(dir, text),
        Message::Assistant { text, .. } => {
            if let Some(text) = text {
                resolve_in_place(dir, text);
            }
        }
        Message::ToolResult { content, seen, .. } => {
            resolve_in_place(dir, content);
            for item in seen {
                match &mut item.media {
                    Media::Picture(image) => resolve_in_place(dir, &mut image.data),
                    Media::Pdf(data) => resolve_in_place(dir, data),
                }
            }
        }
        Message::Image { image, .. } => resolve_in_place(dir, &mut image.data),
    }
}

fn externalize_seen(dir: &Path, seen: &Seen) -> Seen {
    let media = match &seen.media {
        Media::Picture(image) => Media::Picture(Image {
            media_type: image.media_type.clone(),
            data: put_if_large(dir, &image.data),
            width: image.width,
            height: image.height,
        }),
        Media::Pdf(data) => Media::Pdf(put_if_large(dir, data)),
    };
    Seen {
        name: seen.name.clone(),
        media,
    }
}

fn put_if_large(dir: &Path, text: &str) -> String {
    if text.len() > THRESHOLD
        && let Ok(hash) = store(dir, text.as_bytes())
    {
        return format!("{PREFIX}{hash}");
    }
    if text.starts_with(PREFIX) || text.starts_with(ESCAPED_LIT) {
        return format!("{ESCAPED_LIT}{text}");
    }
    text.to_string()
}

/// Resolve a single string field (unescaping literals or hydrating a stored blob reference).
pub(crate) fn resolve_in_place(dir: &Path, text: &mut String) {
    if let Some(original) = text.strip_prefix(ESCAPED_LIT) {
        *text = original.to_string();
        return;
    }
    let Some(hash) = text.strip_prefix(PREFIX) else {
        return;
    };
    if !valid_hash(hash) {
        return;
    }
    match read_blob(dir, hash) {
        Some(loaded) => *text = loaded,
        None => *text = format!("[missing or corrupt session blob {hash}]"),
    }
}

/// Write `bytes` once into `dir/blobs/<sha256>` atomically (mode `0600`, synced before rename)
/// and return its hex hash. An existing empty or corrupted blob at the target path is overwritten.
pub(crate) fn store(dir: &Path, bytes: &[u8]) -> io::Result<String> {
    let hash = sha256_hex(bytes);
    let path = blob_path(dir, &hash);
    if has_valid_blob(&path, &hash) {
        return Ok(hash);
    }
    let blobs = dir.join("blobs");
    let blobs_existed = blobs.exists();
    held::private_dir(&blobs)?;
    if !blobs_existed {
        held::sync_dir(dir)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = blobs.join(format!(".{hash}.{}.{seq}.tmp", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts
        .open(&tmp)
        .and_then(|mut file: File| {
            file.write_all(bytes)?;
            held::sync_file(&file)
        })
        .and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&tmp);
        if has_valid_blob(&path, &hash) {
            return Ok(hash);
        }
        return Err(error);
    }
    held::sync_dir(&blobs)?;
    Ok(hash)
}

fn has_valid_blob(path: &Path, hash: &str) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    !bytes.is_empty() && sha256_hex(&bytes) == hash
}

fn blob_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join("blobs").join(hash)
}

/// Read a stored UTF-8 blob by its validated hex hash, verifying its SHA-256 digest on read.
pub(crate) fn read_blob(dir: &Path, hash: &str) -> Option<String> {
    if !valid_hash(hash) {
        return None;
    }
    let loaded = std::fs::read_to_string(blob_path(dir, hash)).ok()?;
    (sha256_hex(loaded.as_bytes()) == hash).then_some(loaded)
}

/// Collect all valid 64-hex blob hashes referenced structurally by message fields in `message`,
/// ignoring escaped literal text or unrelated JSON fields.
pub(crate) fn collect_message_hashes(message: &Message, out: &mut Vec<String>) {
    let mut push = |text: &str| {
        if let Some(hash) = text.strip_prefix(PREFIX)
            && valid_hash(hash)
        {
            out.push(hash.to_string());
        }
    };
    match message {
        Message::System(text) | Message::User(text) => push(text),
        Message::Assistant { text, .. } => {
            if let Some(text) = text {
                push(text);
            }
        }
        Message::ToolResult { content, seen, .. } => {
            push(content);
            for item in seen {
                match &item.media {
                    Media::Picture(image) => push(&image.data),
                    Media::Pdf(data) => push(data),
                }
            }
        }
        Message::Image { image, .. } => push(&image.data),
    }
}

pub(crate) fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}
