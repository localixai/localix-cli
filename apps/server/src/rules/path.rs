//! A path as an `apply_patch` rule reads it: a glob from the workspace root, as `.gitignore`
//! writes one. A pattern with no `/` names a file at any depth (`*.md`); one with a `/` is
//! anchored at the root, `*` staying within a directory and `**` crossing any number of them. One
//! that ends in `/` names a directory, read the same way, and every file under it (`docs/`: any
//! directory `docs`).

use super::glob::{self, Wild};

/// Why `pattern` cannot be an `apply_patch` rule, if it cannot: it must stay inside the workspace.
pub(super) fn invalid(pattern: &str) -> Option<&'static str> {
    let drive = pattern.as_bytes().get(..2).is_some_and(|head| {
        head.first().is_some_and(u8::is_ascii_alphabetic) && head.get(1) == Some(&b':')
    });
    if pattern.starts_with('/') || pattern.starts_with('~') || pattern.contains('\\') || drive {
        return Some("a path rule is relative to the workspace root, the only place edits reach");
    }
    if pattern.split('/').any(|segment| segment == "..") {
        return Some("a path rule cannot leave the workspace with `..`");
    }
    None
}

/// Whether `path` cannot be read as a safe workspace-relative path: starts at `/`, climbs out
/// with `..`, or (on Windows) carries a backslash or drive prefix.
fn unreadable(path: &str) -> bool {
    let common = path.starts_with('/') || path.split('/').any(|segment| segment == "..");
    let windows_only = cfg!(windows)
        && (path.contains('\\')
            || path.as_bytes().get(..2).is_some_and(|head| {
                head.first().is_some_and(u8::is_ascii_alphabetic) && head.get(1) == Some(&b':')
            }));
    common || windows_only
}

/// Whether `path`, relative to the workspace root, is one `pattern` names. A path that leaves the
/// root or names a directory up (`..`) never matches an allow rule. Matching is
/// ASCII-case-insensitive on macOS and Windows where volumes default to case-insensitive lookups.
pub(super) fn matches(pattern: &str, path: &str) -> bool {
    let path = path.strip_prefix("./").unwrap_or(path);
    if unreadable(path) {
        return false;
    }
    let fold = |s: &str| match cfg!(any(target_os = "macos", windows)) {
        true => s.to_ascii_lowercase(),
        false => s.to_string(),
    };
    let path_folded = fold(path);
    let pattern_folded = fold(pattern.strip_prefix("./").unwrap_or(pattern));
    let segments: Vec<&str> = path_folded.split('/').collect();
    let named = pattern_folded.trim_end_matches('/');
    let parts: Vec<&str> = named.split('/').collect();
    let names = |path: &[&str]| match parts[..] {
        [name] => path
            .last()
            .is_some_and(|last| segment(name.as_bytes(), last.as_bytes())),
        _ => within(&parts, path),
    };
    match named.len() < pattern_folded.len() {
        // A directory: the path is under it when one of the directories it is in is named.
        true => (1..segments.len()).any(|end| names(&segments[..end])),
        false => names(&segments),
    }
}

/// Like [`matches`], for a deny rule: an unreadable path fails closed (treated as a match) rather
/// than bypassing the deny rule.
pub(super) fn matches_deny(pattern: &str, path: &str) -> bool {
    let path = path.strip_prefix("./").unwrap_or(path);
    unreadable(path) || matches(pattern, path)
}

/// Segments matched in order, `**` standing for any number of them, in O(pattern * path) time
/// without exponential recursion.
fn within(pattern: &[&str], path: &[&str]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let (mut star_p, mut star_s) = (None, 0);
    while si < path.len() {
        match pattern.get(pi) {
            Some(&"**") => {
                star_p = Some(pi);
                star_s = si;
                pi += 1;
            }
            Some(pat) if segment(pat.as_bytes(), path[si].as_bytes()) => {
                pi += 1;
                si += 1;
            }
            _ => match star_p {
                Some(sp) => {
                    star_s += 1;
                    si = star_s;
                    pi = sp + 1;
                }
                None => return false,
            },
        }
    }
    while pattern.get(pi) == Some(&"**") {
        pi += 1;
    }
    pi == pattern.len()
}

/// One name matched, `*` standing for any text in it and `?` for one character.
fn segment(pattern: &[u8], name: &[u8]) -> bool {
    glob::matches(pattern, name, Wild::StarAndOne)
}
