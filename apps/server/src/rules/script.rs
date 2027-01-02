//! A command line's text as the shell reads it before its commands: the comments and the bodies
//! of the here-documents taken apart, as no quote opens in them. Read as one, the apostrophe of
//! `# don't` would hide every command up to the next from the rules.

use super::words::blank;

/// A line's text with each kind of it apart.
pub(super) struct Script {
    /// What its commands are read from: no comment and no here-document in it.
    pub commands: String,
    /// Each line of its here-documents: a shell that reads one runs it.
    pub documents: Vec<String>,
}

/// Where the reading of a line stands.
struct Reader<'a> {
    chars: &'a [char],
    at: usize,
    /// The quote it is inside of.
    quote: Option<char>,
    /// How many `${` are open: a `#` there is text.
    braces: usize,
    /// Whether a backtick is open: a comment ends at the one that closes it.
    ticks: bool,
    /// Whether it is inside a word: a `#` there is a character of it.
    word: bool,
    /// The here-documents whose bodies start after this line: the word that ends each, and whether
    /// tabs may stand before it (`<<-`).
    waiting: Vec<(String, bool)>,
    script: Script,
}

/// What ends a word, but for a blank.
const OPERATORS: &str = ";&|()<>";

/// `line` read apart.
pub(super) fn read(line: &str) -> Script {
    let chars: Vec<char> = line.chars().collect();
    let mut reader = Reader {
        chars: &chars,
        at: 0,
        quote: None,
        braces: 0,
        ticks: false,
        word: false,
        waiting: vec![],
        script: Script {
            commands: String::with_capacity(line.len()),
            documents: vec![],
        },
    };
    while let Some(&c) = chars.get(reader.at) {
        reader.step(c);
    }
    reader.script
}

impl Reader<'_> {
    /// Read on from `c`, the character it stands at.
    fn step(&mut self, c: char) {
        let next = self.chars.get(self.at + 1).copied();
        match (self.quote, c) {
            (Some('\''), _) => {
                self.quote = (c != '\'').then_some('\'');
                self.keep(1);
            }
            (_, '\\') => {
                // A backslash before a line's end joins the two: no part of a word.
                self.word |= next != Some('\n');
                self.keep(2);
            }
            (Some(open), _) if c == open => {
                self.quote = None;
                self.keep(1);
            }
            (None, '$') if next == Some('\'') => self.escaped(),
            (None, '\'' | '"') => {
                (self.quote, self.word) = (Some(c), true);
                self.keep(1);
            }
            (_, '$') if next == Some('{') => {
                (self.braces, self.word) = (self.braces + 1, true);
                self.keep(2);
            }
            (_, '}') if self.braces > 0 => {
                self.braces -= 1;
                self.keep(1);
            }
            (_, '`') => {
                (self.ticks, self.word) = (!self.ticks, false);
                self.keep(1);
            }
            (None, '#') if !self.word && self.braces == 0 => {
                let rest = self.chars.get(self.at..).unwrap_or_default();
                let ends = |c: &char| *c == '\n' || (*c == '`' && self.ticks);
                self.at += rest.iter().position(ends).unwrap_or(rest.len());
            }
            (None, '<') if next == Some('<') => self.document(),
            (None, '\n') => {
                self.word = false;
                self.keep(1);
                self.bodies();
            }
            (None, _) => {
                self.word = !(blank(c) || OPERATORS.contains(c));
                self.keep(1);
            }
            (Some(_), _) => self.keep(1),
        }
    }

    /// Take the next `count` characters as the commands' own.
    fn keep(&mut self, count: usize) {
        let end = (self.at + count).min(self.chars.len());
        let kept = self.chars.get(self.at..end).unwrap_or_default();
        self.script.commands.extend(kept);
        self.at = end;
    }

    /// `$'…'`, whose `\'` closes nothing: kept with its escapes left out.
    fn escaped(&mut self) {
        self.word = true;
        self.keep(2);
        while let Some(&c) = self.chars.get(self.at) {
            match c {
                '\\' => self.at += 2,
                '\'' => return self.keep(1),
                _ => self.keep(1),
            }
        }
    }

    /// `<<word`, `<<-word` or `<<<`, kept: the first two start a here-document on the next line.
    fn document(&mut self) {
        self.word = false;
        self.keep(2);
        let tabs = match self.chars.get(self.at) {
            Some('<') => return self.keep(1),
            Some('-') => {
                self.keep(1);
                true
            }
            _ => false,
        };
        while self.chars.get(self.at).is_some_and(|c| " \t".contains(*c)) {
            self.keep(1);
        }
        let (mut end, mut quote) = (String::new(), None);
        while let Some(&c) = self.chars.get(self.at) {
            match (quote, c) {
                (Some(open), c) if c == open => quote = None,
                (None, '\'' | '"') => quote = Some(c),
                (None, c) if blank(c) || OPERATORS.contains(c) => break,
                (None, '\\') => {
                    self.keep(1);
                    if let Some(&escaped) = self.chars.get(self.at) {
                        end.push(escaped);
                        self.keep(1);
                    }
                    continue;
                }
                _ => end.push(c),
            }
            self.keep(1);
        }
        self.waiting.push((end, tabs));
    }

    /// The bodies of the here-documents the line before asked for, each up to its last word.
    fn bodies(&mut self) {
        for (end, tabs) in std::mem::take(&mut self.waiting) {
            while self.at < self.chars.len() {
                let rest = self.chars.get(self.at..).unwrap_or_default();
                let length = rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
                let line: String = rest.iter().take(length).collect();
                let trimmed = line.trim_end_matches('\r');
                self.at += length + 1;
                match trimmed.trim_start_matches(|c| tabs && c == '\t') == end {
                    true => break,
                    false => self.script.documents.push(trimmed.to_string()),
                }
            }
        }
    }
}
