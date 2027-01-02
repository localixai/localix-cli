//! Lightweight session metadata cache (`<dir>/index.json`, mode `0600`) keyed by `(file_len,
//! mtime)`. Accelerates session listing, counting, and naming without scanning unchanged `.jsonl`
//! files; the `.jsonl` files remain the single source of truth.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::history::Session;
use serde::{Deserialize, Serialize};

use crate::{Named, held, journal};

/// On-disk index schema version.
const VERSION: u32 = 3;
/// Monotonic counter for atomic index temp files.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Cached header + summary metadata for one `<id>.jsonl` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub id: String,
    pub created: u64,
    pub updated: u64,
    pub workspace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_goal: String,
    pub turn_count: usize,
    pub has_task: bool,
    pub file_len: u64,
    pub mtime_secs: u64,
    pub mtime_nanos: u32,
}

impl Entry {
    /// Header-only [`Session`] matching [`journal::begun`] (zero tasks decoded).
    pub(crate) fn as_begun(&self) -> Session {
        Session {
            id: self.id.clone(),
            created: self.created,
            updated: self.created,
            workspace: self.workspace.clone(),
            parent: self.parent.clone(),
            forked_from: self.forked_from.clone(),
            name: self.name.clone(),
            ..Session::default()
        }
    }

    pub(crate) fn matches(&self, len: u64, mtime: (u64, u32)) -> bool {
        self.file_len == len && self.mtime_secs == mtime.0 && self.mtime_nanos == mtime.1
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Index {
    version: u32,
    entries: BTreeMap<String, Entry>,
}

impl Index {
    /// Load `<dir>/index.json` if present and matching [`VERSION`]; otherwise empty.
    pub(crate) fn load(dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(dir.join("index.json")) else {
            return Self {
                version: VERSION,
                entries: BTreeMap::new(),
            };
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(index) if index.version == VERSION => index,
            Ok(_) | Err(_) => Self {
                version: VERSION,
                entries: BTreeMap::new(),
            },
        }
    }

    /// Look up a cached entry only if its `(len, mtime)` still matches the file on disk.
    pub(crate) fn fresh(&self, id: &str, len: u64, mtime: (u64, u32)) -> Option<&Entry> {
        self.entries
            .get(id)
            .filter(|entry| entry.matches(len, mtime))
    }

    /// Persist the index atomically (`0600`) to `<dir>/index.json` (best-effort cache).
    pub(crate) fn save(&self, dir: &Path) {
        if held::private_dir(dir).is_err() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".index.{}.{seq}.tmp", std::process::id()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let wrote = opts
            .open(&tmp)
            .and_then(|mut file| file.write_all(&bytes))
            .and_then(|()| std::fs::rename(&tmp, dir.join("index.json")));
        if wrote.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Refresh the cached summary for every `.jsonl` file in `dir` whose `(len, mtime)` changed,
    /// pruning deleted sessions and saving `index.json` if anything changed.
    pub(crate) fn refresh(dir: &Path) -> Vec<Entry> {
        let mut index = Self::load(dir);
        let mut dirty = false;
        let mut live = BTreeMap::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|ext| ext == "jsonl") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|id| held::is_safe_id(id))
            else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let stamp = stamp_of(modified);
            let len = meta.len();
            let item = if let Some(cached) = index.fresh(id, len, stamp) {
                cached.clone()
            } else if let Some(scanned) = scan_file(id, &path, len, stamp) {
                dirty = true;
                scanned
            } else {
                continue;
            };
            live.insert(id.to_string(), item);
        }
        if live.len() != index.entries.len() {
            dirty = true;
        }
        index.entries = live;
        if dirty {
            index.save(dir);
        }
        // By id from the last, which the sort keeps where two ended in one second.
        let mut out: Vec<Entry> = index.entries.into_values().rev().collect();
        out.sort_by_cached_key(|entry| Reverse(entry.updated));
        out
    }

    /// Resolve [`Named`] for `id` using a pre-loaded index when fresh, falling back to
    /// `journal::named`.
    pub(crate) fn named_in(&self, id: &str, path: &Path) -> std::io::Result<Named> {
        let meta = std::fs::metadata(path)?;
        if let Ok(modified) = meta.modified()
            && let Some(entry) = self.fresh(id, meta.len(), stamp_of(modified))
        {
            return Ok(Named {
                title: entry.title.clone(),
                goal: entry.first_goal.clone(),
            });
        }
        journal::named(&mut BufReader::new(File::open(path)?))
    }

    /// Resolve [`Named`] for `id` using the index when fresh, falling back to `journal::named`.
    pub(crate) fn named(dir: &Path, id: &str, path: &Path) -> std::io::Result<Named> {
        Self::load(dir).named_in(id, path)
    }

    /// Resolve the latest workspace of one session `id` using the index when fresh, else scanning
    /// only `path` without touching other session files (P3 #8).
    pub(crate) fn workspace_of(
        dir: &Path,
        id: &str,
        path: &Path,
    ) -> Result<String, contracts::history::HistoryError> {
        let meta = std::fs::metadata(path).map_err(|error| {
            contracts::history::HistoryError::Unreadable {
                id: id.to_string(),
                why: error.to_string(),
            }
        })?;
        let stamp = meta.modified().map_or((0, 0), stamp_of);
        let len = meta.len();
        if let Some(entry) = Self::load(dir).fresh(id, len, stamp) {
            return Ok(entry.workspace.clone());
        }
        Ok(scan_file(id, path, len, stamp).map_or_else(String::new, |entry| entry.workspace))
    }
}

/// Extract `(secs, nanos)` since Unix epoch from a `SystemTime`.
pub(crate) fn stamp_of(time: SystemTime) -> (u64, u32) {
    time.duration_since(UNIX_EPOCH)
        .map_or((0, 0), |dur| (dur.as_secs(), dur.subsec_nanos()))
}

fn scan_file(id: &str, path: &Path, file_len: u64, mtime: (u64, u32)) -> Option<Entry> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    let mut first = String::new();
    if reader.read_line(&mut first).ok()? == 0 || !first.ends_with('\n') {
        return None;
    }
    let session = journal::begun(id, &first).ok()?;
    let mut entry = Entry {
        id: id.to_string(),
        created: session.created,
        updated: session.created,
        workspace: session.workspace,
        parent: session.parent,
        forked_from: session.forked_from,
        name: session.name,
        title: String::new(),
        first_goal: String::new(),
        turn_count: 0,
        has_task: false,
        file_len,
        mtime_secs: mtime.0,
        mtime_nanos: mtime.1,
    };
    let mut line = Vec::new();
    loop {
        let n = reader.read_until(b'\n', &mut line).ok()?;
        if n == 0 || !line.ends_with(b"\n") {
            break;
        }
        match journal::Line::read_bytes(&line) {
            Ok(journal::Line::Turn(turn)) => {
                entry.has_task = true;
                entry.turn_count += 1;
                entry.updated = entry.updated.max(turn.at);
                if entry.first_goal.is_empty() {
                    entry.first_goal = turn.into_owned().goal;
                }
            }
            Ok(journal::Line::TaskBegin { goal, at, .. }) => {
                entry.has_task = true;
                entry.turn_count += 1;
                entry.updated = entry.updated.max(at);
                if entry.first_goal.is_empty() {
                    entry.first_goal = goal.into_owned();
                }
            }
            Ok(journal::Line::TaskEnd { at, .. }) => {
                entry.has_task = true;
                entry.updated = entry.updated.max(at);
            }
            Ok(journal::Line::Title { title, .. }) if !title.is_empty() => {
                entry.title = title.into_owned();
            }
            Ok(journal::Line::Config { workspace, .. }) if !workspace.is_empty() => {
                entry.workspace = workspace.into_owned();
            }
            Ok(_) | Err(_) => {}
        }
        line.clear();
    }
    Some(entry)
}
