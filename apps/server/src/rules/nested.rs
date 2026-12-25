//! A command line's substitutions taken apart, for a deny: `split` cuts a line where one opens, so
//! `git -C $(pwd) push` is `git -C` and `push` to it, and no part of it is a push.

use std::mem::take;

/// What stands in a command for the word a substitution gives it.
const WORD: char = '_';

/// A text being read: the line, or what a substitution in it runs.
#[derive(Default)]
struct Level {
    text: String,
    quote: Option<char>,
    /// Whether a backtick closes it, and not a `)`.
    tick: bool,
    /// The `(` open in it.
    groups: usize,
}

/// `line` with a word in place of each substitution (`$(…)`, backticks, `<(…)`), and what each
/// runs, read the same way; none when it has no substitution.
pub(super) fn readings(line: &str) -> Vec<String> {
    let (mut read, mut outer, mut level) = (vec![], vec![], Level::default());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let quote = level.quote;
        let group = chars.peek() == Some(&'(');
        let opens = group && (c == '$' || (quote.is_none() && matches!(c, '<' | '>')));
        let closes = match level.tick {
            true => c == '`',
            false => c == ')' && quote.is_none() && level.groups == 0 && !outer.is_empty(),
        };
        if quote == Some('\'') {
            level.quote = quote.filter(|_| c != '\'');
            level.text.push(c);
        } else if c == '\\' {
            level.text.push(c);
            level.text.extend(chars.next());
        } else if closes {
            read.push(take(&mut level.text));
            level = outer.pop().unwrap_or_default();
        } else if opens || c == '`' {
            if opens {
                chars.next();
            }
            level.text.push(WORD);
            let inner = Level {
                tick: !opens,
                ..Level::default()
            };
            outer.push(std::mem::replace(&mut level, inner));
        } else {
            match (quote, c) {
                (None, '\'' | '"') => level.quote = Some(c),
                (Some(open), c) if c == open => level.quote = None,
                (None, '(') => level.groups += 1,
                (None, ')') => level.groups = level.groups.saturating_sub(1),
                _ => {}
            }
            level.text.push(c);
        }
    }
    if read.is_empty() && outer.is_empty() {
        return read;
    }
    outer.push(level);
    read.extend(outer.into_iter().map(|level| level.text));
    read
}
