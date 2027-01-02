//! `--allow` and `--deny`: rules on what runs without asking, each a tool and what of it is meant
//! (`bash(cargo test *)`, `apply_patch(docs/**)`, `jobs`). A deny rule refuses what it names in
//! every mode; an allow rule lets what it names run where the mode would ask or, with no one to
//! ask, refuse. A read-only mode stays read-only whatever is allowed. They come from the command
//! line and the person's settings: a rule read from the repository would let a pull request allow
//! itself.

mod command;
mod git;
mod glob;
mod nested;
mod path;
mod script;
mod split;
mod words;
mod wrappers;

use contracts::gate::Subject;

use self::glob::Wild;

/// Whether `line` is one command as written, a program and names alone: nothing before, around or
/// after it that runs something of its own, no file read or written by a redirect, and no option,
/// nor a glob the shell could make one of.
pub(crate) fn bare_command(line: &str) -> bool {
    let one = command::sure(line).is_some_and(|parts| parts == [line]);
    let option = |word: &String| word.starts_with('-');
    one && !line.contains(['\n', '<'])
        && !words::words(line).iter().any(option)
        && !words::spilled(line).contains(&true)
}

/// The tools a rule can name, and whether a pattern can narrow it: a command's text for `bash`,
/// a path for `apply_patch`. The others are named whole.
const TOOLS: [(&str, bool); 3] = [("bash", true), ("apply_patch", true), ("jobs", false)];

/// What the rules say of an effect before the mode does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ruling {
    Allowed,
    /// Refused, and why, naming the rule.
    Denied(String),
    /// No rule settles it: the mode decides.
    Unsettled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    text: String,
    tool: &'static str,
    /// `None`: every call of the tool.
    pattern: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rules {
    allow: Vec<Rule>,
    deny: Vec<Rule>,
}

impl Rules {
    /// The rules as the flags give them; an error names the rule it could not read.
    pub(crate) fn new(allow: &[String], deny: &[String]) -> Result<Self, String> {
        let read = |list: &[String]| {
            list.iter()
                .map(|text| rule(text))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            allow: read(allow)?,
            deny: read(deny)?,
        })
    }

    /// These rules and `more`'s, as one set: a mode's and the command line's.
    pub(crate) fn with(&self, more: &Self) -> Self {
        let join = |a: &[Rule], b: &[Rule]| [a, b].concat();
        Self {
            allow: join(&self.allow, &more.allow),
            deny: join(&self.deny, &more.deny),
        }
    }

    /// What the rules say of `tool` acting on `subject`, read by its kind: a command part by
    /// part, a path or a server's address whole. Deny first, then allow. A command `jobs` runs
    /// (a monitor's) is a command: `bash`'s denies refuse it too, as they would at the shell.
    pub(crate) fn judge(&self, tool: &str, subject: Subject<'_>) -> Ruling {
        let runs_a_command = tool == "jobs" && matches!(subject, Subject::Command(_));
        let mut deny = (self.deny.iter().enumerate())
            .filter(|(_, rule)| rule.tool == tool || (runs_a_command && rule.tool == "bash"));
        // A command is read once, for the first rule that has to look into it.
        let mut parts = None;
        let denies = |(_, rule): &(usize, &Rule)| match (rule.pattern.as_deref(), subject) {
            (None, _) => true,
            (Some(pattern), Subject::Command(line)) => {
                let parts = parts.get_or_insert_with(|| command::every(line));
                parts.iter().any(|part| command::matches(pattern, part))
            }
            (Some(pattern), Subject::None | Subject::Path(_) | Subject::Address(_)) => {
                names_deny(pattern, subject)
            }
        };
        if let Some((at, rule)) = deny.find(denies) {
            return Ruling::Denied(format!("refused by {}", rule.named("deny", at)));
        }
        match allows(&self.allow, tool, subject) {
            true => Ruling::Allowed,
            false => Ruling::Unsettled,
        }
    }

    /// Whether every tool is allowed whole: then nothing is left to ask or refuse.
    pub(crate) fn allows_every_tool(&self) -> bool {
        TOOLS.iter().all(|(tool, _)| {
            (self.allow.iter()).any(|rule| rule.tool == *tool && rule.pattern.is_none())
        })
    }

    /// The rules as the model reads them in its context, or `None` with none given. A tool
    /// allowed whole is not held to a pattern; one allowed by a pattern is, part by part.
    pub(crate) fn describe(&self) -> Option<String> {
        if self.allow.is_empty() && self.deny.is_empty() {
            return None;
        }
        let list = |rules: Vec<(usize, &Rule)>, kind: &str| {
            (rules.iter())
                .map(|(at, rule)| rule.shown(kind, *at))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (whole, patterned): (Vec<_>, Vec<_>) =
            (self.allow.iter().enumerate()).partition(|(_, rule)| rule.pattern.is_none());
        let mut said = vec![];
        if !whole.is_empty() {
            said.push(format!(
                "Allowed without asking, whatever they do: {}. This is what may run, not what \
                 the task is: the goal says what to do.",
                list(whole, "allow")
            ));
        }
        if !patterned.is_empty() {
            said.push(format!(
                "Allowed without asking: {}. A command is allowed only when every part of it \
                 (split at `&&`, `||`, `;`, `|`) matches one, with no `$(…)`, backticks or \
                 redirect to a file.",
                list(patterned, "allow")
            ));
        }
        if !self.deny.is_empty() {
            said.push(format!(
                "Always refused: {}.",
                list(self.deny.iter().enumerate().collect(), "deny")
            ));
        }
        Some(said.join(" "))
    }
}

impl Rule {
    /// Whether it names a server's address with a query, which may hold a key: its text is then
    /// never shown, to the model or in a refusal. A pattern that could match such an address
    /// counts too: one that names a scheme, or opens with a wildcard, and holds a `?`.
    fn keyed(&self) -> bool {
        self.pattern.as_deref().is_some_and(|pattern| {
            (pattern.contains("://") || pattern.starts_with('*')) && pattern.contains('?')
        })
    }

    /// How the model reads it in a list: its text, or, keyed, its place among the `kind` rules.
    fn shown(&self, kind: &str, at: usize) -> String {
        match self.keyed() {
            true => format!("HTTP MCP {kind} rule #{}", at + 1),
            false => format!("`{}`", self.text),
        }
    }

    /// How a refusal names it.
    fn named(&self, kind: &str, at: usize) -> String {
        match self.keyed() {
            true => format!("the {}", self.shown(kind, at)),
            false => format!("the rule {}", self.shown(kind, at)),
        }
    }
}

/// Whether `pattern` names the whole of `subject`, a path or a server's address; a command is
/// judged part by part, never whole, and with nothing to judge, no pattern names it.
fn names(pattern: &str, subject: Subject<'_>) -> bool {
    match subject {
        Subject::None | Subject::Command(_) | Subject::Path("") | Subject::Address("") => false,
        Subject::Path(path) => path::matches(pattern, path),
        Subject::Address(address) => {
            glob::matches(pattern.as_bytes(), address.as_bytes(), Wild::Star)
        }
    }
}

/// Like [`names`], for deny rules: unreadable paths fail closed.
fn names_deny(pattern: &str, subject: Subject<'_>) -> bool {
    match subject {
        Subject::Path(path) if !path.is_empty() => path::matches_deny(pattern, path),
        Subject::None | Subject::Command(_) | Subject::Path(_) | Subject::Address(_) => {
            names(pattern, subject)
        }
    }
}

/// Whether `tool` acting on `subject` is allowed: by a rule on the whole tool, or by its patterns;
/// a command only when each of its parts is, by any of them, and none hides another.
fn allows(rules: &[Rule], tool: &str, subject: Subject<'_>) -> bool {
    let ours = rules.iter().filter(|rule| rule.tool == tool);
    if ours.clone().any(|rule| rule.pattern.is_none()) {
        return true;
    }
    let patterns: Vec<&str> = ours.filter_map(|rule| rule.pattern.as_deref()).collect();
    match subject {
        Subject::Command(line) if !line.is_empty() && !patterns.is_empty() => command::sure(line)
            .is_some_and(|parts| {
                (parts.iter()).all(|part| {
                    (patterns.iter()).any(|pattern| command::matches_allow(pattern, part))
                })
            }),
        Subject::None | Subject::Command(_) | Subject::Path(_) | Subject::Address(_) => {
            (patterns.iter()).any(|pattern| names(pattern, subject))
        }
    }
}

/// `tool` or `tool(pattern)`; the tool's name in any case, `tool(*)` the same as `tool`.
fn rule(text: &str) -> Result<Rule, String> {
    let wrong = |why: &str| format!("the rule `{text}` cannot be read: {why}");
    let trimmed = text.trim();
    let (name, pattern) = match trimmed.split_once('(') {
        Some((name, rest)) => {
            let pattern = rest
                .strip_suffix(')')
                .ok_or_else(|| wrong("it has no closing `)`"))?;
            (name, Some(pattern.trim()))
        }
        None => (trimmed, None),
    };
    let name = name.trim().to_ascii_lowercase();
    let Some(&(tool, narrowed)) = TOOLS.iter().find(|(tool, _)| *tool == name) else {
        let known = TOOLS.map(|(tool, _)| tool).join(", ");
        return Err(wrong(&format!("a rule names one of {known}")));
    };
    let pattern = match pattern {
        None | Some("*") => None,
        Some("") => return Err(wrong("the parentheses are empty")),
        Some(_) if !narrowed => {
            return Err(wrong(&format!(
                "`{tool}` is named whole, without a pattern"
            )));
        }
        Some(pattern) => match path::invalid(pattern).filter(|_| tool == "apply_patch") {
            Some(why) => return Err(wrong(why)),
            None => Some(pattern.to_string()),
        },
    };
    Ok(Rule {
        text: trimmed.to_string(),
        tool,
        pattern,
    })
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
