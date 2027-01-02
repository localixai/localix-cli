//! What is known of a server's tools: what it said of each when it last listed them, and what each
//! was seen to give. Kept between sessions, so a program can be written before anything is asked: a
//! model that does not know what a tool gives spends a turn on each to find out.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::config::{Server, Transport, shown};
use super::types::{DIGITS, Type, identifier};

/// The most characters a tool's own words, and its types, take beside the others.
const WORDS: usize = 160;
const TYPE: usize = 400;
/// The servers whose files are kept, the ones learnt of last.
const FILES: usize = 100;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Known {
    /// Each tool as the server describes it, what a program needs of it alone.
    tools: Vec<Value>,
    /// What each tool's answers were seen to be, by its name.
    gives: BTreeMap<String, Type>,
}

impl Known {
    /// What an earlier session kept at `path`: nothing, when it kept nothing that can be read.
    pub(super) fn read(path: &Path) -> Self {
        let kept = fs::read_to_string(path).ok();
        kept.and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default()
    }

    /// Kept at `path`, in a folder that is the person's alone, for the sessions after this one, with
    /// what one beside it learnt meanwhile; the files that changed longest ago make room for it.
    pub(super) fn keep(mut self, path: &Path) -> io::Result<()> {
        for (tool, gave) in Self::read(path).gives {
            if self.tools.iter().any(|told| name(told) == tool) {
                self.learn(&tool, gave);
            }
        }
        let folder = path.parent().unwrap_or(path);
        crate::private::folder(folder)?;
        crate::fs::write_whole(path, &serde_json::to_vec(&self)?)?;
        let mut files: Vec<_> = (fs::read_dir(folder)?.flatten())
            .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
            .collect();
        files.sort_unstable();
        for (_, old) in files.iter().rev().skip(FILES) {
            fs::remove_file(old)?;
        }
        Ok(())
    }

    /// The server listed `tools`: whether that is news.
    pub(super) fn listed(&mut self, tools: &[Value]) -> bool {
        let needed = [
            "name",
            "description",
            "inputSchema",
            "outputSchema",
            "annotations",
        ];
        let told = |tool: &Value| {
            let mut fields = Map::new();
            for name in needed {
                if let Some(value) = tool.get(name) {
                    fields.insert(name.to_owned(), value.clone());
                }
            }
            Value::Object(fields)
        };
        let tools: Vec<Value> = tools.iter().map(told).collect();
        if tools == self.tools {
            return false;
        }
        (self.gives).retain(|tool, _| tools.iter().any(|told| name(told) == tool));
        self.tools = tools;
        true
    }

    /// `tool` answered with something of the type `gave`: whether that is news.
    pub(super) fn learn(&mut self, tool: &str, gave: Type) -> bool {
        let known = self.gives.entry(tool.to_owned()).or_default();
        let truer = known.clone().join(gave);
        let news = truer != *known;
        *known = truer;
        news
    }

    /// Whether it was ever listed.
    pub(super) fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// The tool a program calls `called`: by its own name, or by the one an identifier can hold.
    pub(super) fn tool(&self, called: &str) -> Option<&str> {
        let names = || self.tools.iter().map(name);
        (names().find(|name| *name == called))
            .or_else(|| names().find(|name| alias(name) == called))
    }

    /// What `tool` takes, as its server's schema says it; null when it is not known.
    pub(super) fn takes(&self, tool: &str) -> &Value {
        let known = self.tools.iter().find(|told| name(told) == tool);
        known.map_or(&Value::Null, |tool| &tool["inputSchema"])
    }

    /// Whether `tool`'s server says that it only reads.
    pub(super) fn reads(&self, tool: &str) -> bool {
        let known = self.tools.iter().find(|told| name(told) == tool);
        known.is_some_and(|tool| tool["annotations"]["readOnlyHint"] == true)
    }

    /// Its tools as the functions of `server` a program calls, a line each, in about `room`
    /// characters: those that were used first, then as many as there is room for, the rest named, or
    /// counted when their names alone are too many.
    pub(super) fn told(&self, server: &str, room: usize) -> String {
        let (used, unused): (Vec<_>, Vec<_>) =
            (self.tools.iter()).partition(|tool| self.gives.contains_key(name(tool)));
        let whole: usize = self
            .tools
            .iter()
            .map(|tool| self.line(server, tool).len())
            .sum();
        // In the server's own order when there is room for all.
        let order: Vec<&Value> = match whole <= room {
            true => self.tools.iter().collect(),
            false => used.into_iter().chain(unused).collect(),
        };
        let (mut told, mut named) = (String::new(), vec![]);
        for tool in order {
            let line = self.line(server, tool);
            match named.is_empty() && told.len() + line.len() <= room {
                true => told.push_str(&line),
                false => named.push(alias(name(tool))),
            }
        }
        if let Some(first) = named.first() {
            let mut names = String::new();
            let shown = named.iter().take_while(|name| {
                let fits = names.len() + name.len() <= room / 4;
                names.push_str(name);
                names.push_str(", ");
                fits
            });
            let shown = shown.count().max(1);
            let names = named.get(..shown).unwrap_or_default().join(", ");
            let more = match named.len() - shown {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            let _ = writeln!(
                told,
                "{server} also has {names}{more}: `types(\"{server}.{first}\")` says what one takes, \
                 `types(\"{server}\")` gives a line for each."
            );
        }
        told
    }

    fn line(&self, server: &str, tool: &Value) -> String {
        let words = one_line(tool["description"].as_str().unwrap_or_default(), WORDS);
        let words = match words.as_str() {
            "" => words,
            said => format!(" // {said}"),
        };
        format!("{}{words}\n", self.signature(server, tool, TYPE))
    }

    fn signature(&self, server: &str, tool: &Value, limit: usize) -> String {
        let takes = match Type::of_schema(&tool["inputSchema"]).text(limit) {
            none if none == "{}" => String::new(),
            takes => takes,
        };
        // What a server declares its answers to be stands over the few of them that were seen.
        let declared = Type::of_schema(&tool["outputSchema"]);
        let seen = self.gives.get(name(tool));
        let gives = match seen.filter(|_| !declared.says()).unwrap_or(&declared) {
            known if known.says() => format!(": {}", known.text(limit)),
            _ => String::new(),
        };
        // By its own name in brackets, where an identifier would be another tool's.
        let (own, plain) = (name(tool), alias(name(tool)));
        let first = self
            .tools
            .iter()
            .map(name)
            .find(|name| alias(name) == plain);
        match first == Some(own) {
            true => format!("{server}.{plain}({takes}){gives}"),
            false => format!("{server}[{}]({takes}){gives}", Value::from(own)),
        }
    }

    /// All there is on the one tool a program calls `called`: its types, its own words, and what it
    /// says of each argument.
    pub(super) fn explained(&self, server: &str, called: &str) -> Option<String> {
        let named = self.tool(called)?;
        let tool = self.tools.iter().find(|tool| name(tool) == named)?;
        let signature = self.signature(server, tool, usize::MAX);
        let words = tool["description"].as_str().unwrap_or_default().trim();
        Some(format!("{signature}\n{words}\n{}\n", tool["inputSchema"]))
    }
}

/// The file that keeps what is known of `server`, called `alias`: named by what tells it from
/// another in the sessions to come, with none of its secrets: its name, the program or the address
/// (without its query) it is reached at, and a plugin's own folder.
pub(super) fn file(server: &Server, alias: &str) -> String {
    let mut hash = std::hash::DefaultHasher::new();
    server.name.hash(&mut hash);
    let folder = server.plugin.as_ref().map(|plugin| &plugin.cwd);
    folder.hash(&mut hash);
    match &server.transport {
        Transport::Stdio { command, args, .. } => (command, args).hash(&mut hash),
        // An id in it, or a port, is new each time: digits that no name has so many of.
        Transport::Http { address, .. } => (shown(address).split('/'))
            .filter(|part| part.bytes().filter(u8::is_ascii_digit).count() <= DIGITS)
            .for_each(|part| part.hash(&mut hash)),
    }
    format!("{alias}-{:016x}.json", hash.finish())
}

fn name(tool: &Value) -> &str {
    tool["name"].as_str().unwrap_or_default()
}

/// `name` as a program writes it: what an identifier cannot hold is `_`.
pub(super) fn alias(name: &str) -> String {
    let plain = |c: char| match identifier(&c.to_string()) || c.is_ascii_digit() {
        true => c,
        false => '_',
    };
    let written: String = name.chars().map(plain).collect();
    match identifier(&written) {
        true => written,
        false => format!("_{written}"),
    }
}

/// `text` on one line, the first `limit` characters of it: a server's words, which the model reads
/// beside its own instructions, hold no line that could pass for one.
pub(super) fn one_line(text: &str, limit: usize) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let line = words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match line.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or_default().trim_end()),
        None => line,
    }
}

#[cfg(test)]
#[path = "known_tests.rs"]
mod tests;
