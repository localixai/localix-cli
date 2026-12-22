//! A command line cut into the commands it runs, at the operators the shell has between them, and
//! what in it only the shell can say (a substitution, an expansion, a redirect to a file).

/// A line cut at its operators, outside quotes, with a mark for what an allow cannot be sure of.
pub(super) struct Split {
    pub parts: Vec<String>,
    pub unsure: bool,
}

/// `line` cut into the commands it runs, inside a substitution too.
pub(super) fn split(line: &str) -> Split {
    let chars: Vec<char> = line.chars().collect();
    let mut split = Split {
        parts: vec![],
        unsure: false,
    };
    let mut part = String::new();
    let (mut single, mut double) = (false, false);
    // Whether nothing but line ends came after the last command: none is missing then.
    let mut ended = false;
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let next = chars.get(at + 1).copied();
        ended &= c.is_whitespace();
        let cut = |width: usize, split: &mut Split, part: &mut String| {
            split.parts.push(part.trim().to_string());
            part.clear();
            width
        };
        let width = match c {
            '\'' if !double => {
                single = !single;
                part.push(c);
                1
            }
            _ if single => {
                part.push(c);
                1
            }
            '\\' => {
                part.push(c);
                part.extend(next);
                2
            }
            '"' => {
                double = !double;
                part.push(c);
                1
            }
            '`' => {
                split.unsure = true;
                cut(1, &mut split, &mut part)
            }
            '$' if next == Some('(') => {
                split.unsure = true;
                cut(2, &mut split, &mut part)
            }
            ')' if !double => cut(1, &mut split, &mut part),
            // A parameter (`$X`, `${X:-…}`, `$@`) or `$'…'`: what the word is, the shell decides.
            '$' if next.is_some_and(|next| expands(next, double)) => {
                split.unsure = true;
                part.push(c);
                1
            }
            _ if double => {
                part.push(c);
                1
            }
            '<' | '>' if next == Some('(') => {
                split.unsure = true;
                cut(2, &mut split, &mut part)
            }
            '(' => {
                split.unsure = true;
                cut(1, &mut split, &mut part)
            }
            '{' if brace(&chars[at..]) => {
                split.unsure = true;
                part.push(c);
                1
            }
            '<' => {
                split.unsure |= next == Some('<');
                part.push_str(apart(&part));
                part.push(c);
                1
            }
            '>' => redirect(&chars, at, &mut part, &mut split),
            '&' if next == Some('>') => {
                split.unsure = true;
                part.push_str(apart(&part));
                part.push(c);
                1
            }
            '&' | '|' if next == Some(c) => cut(2, &mut split, &mut part),
            '|' if next == Some('&') => cut(2, &mut split, &mut part),
            // A blank line, or a line's end after `&&`, is nothing.
            '\n' if part.trim().is_empty() => 1,
            '&' | '|' | ';' | '\n' => {
                ended = c == '\n';
                cut(1, &mut split, &mut part)
            }
            _ => {
                part.push(c);
                1
            }
        };
        at += width;
    }
    split.unsure |= single || double;
    if !ended {
        split.parts.push(part.trim().to_string());
    }
    split
}

/// Whether `$` before `next` expands: a name, a digit, a special parameter, `${`, and, outside
/// double quotes, `$'…'` and `$"…"` (inside them, `"foo$"` is a `$`).
fn expands(next: char, double: bool) -> bool {
    next.is_ascii_alphanumeric() || "_{@*#?-$!".contains(next) || (!double && "'\"".contains(next))
}

/// Whether `rest`, from an unquoted `{`, is a brace expansion: an unquoted `,` or `..` before its
/// unquoted `}`, in one word as the shell reads it, quotes and `\ ` inside it (`{a,"b c"}`,
/// `{1..3}`; not `HEAD@{1}`).
fn brace(rest: &[char]) -> bool {
    let (mut quote, mut listed, mut at) = (None, false, 1);
    while let Some(&c) = rest.get(at) {
        match (quote, c) {
            (None, '}') => return listed,
            (None, c) if c.is_whitespace() || ";|&<>()".contains(c) => return false,
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            (None | Some('"'), '\\') => at += 1,
            (None, ',') => listed = true,
            (None, '.') => listed |= rest.get(at + 1) == Some(&'.'),
            _ => {}
        }
        at += 1;
    }
    false
}

/// What stands between `part` and a redirect right after it: a blank after a word (`make>log` is
/// `make >log`), nothing after a descriptor (`2>log`, `&>log`) or another redirect (`<<`).
fn apart(part: &str) -> &'static str {
    let word = part.rsplit(char::is_whitespace).next().unwrap_or_default();
    match word
        .chars()
        .all(|c| c.is_ascii_digit() || "&<>".contains(c))
    {
        true => "",
        false => " ",
    }
}

/// An output redirect kept in the part; one to a file, not `/dev/null` or a descriptor, makes the
/// line unsure (the rule names the command, not what it writes). A descriptor is the whole word
/// after `&`: digits, `-`, or digits and `-`; the shell takes `>&2x` as the file `2x`.
fn redirect(chars: &[char], at: usize, part: &mut String, split: &mut Split) -> usize {
    let mut end = at + 1;
    if chars.get(end) == Some(&'>') {
        end += 1;
    }
    let rest: String = chars[end..].iter().collect();
    let rest = rest.trim_start();
    let target = rest
        .split(|c: char| c.is_whitespace() || ";|&".contains(c))
        .next()
        .unwrap_or_default();
    let descriptor = rest.strip_prefix('&').and_then(|after| {
        let fd = after
            .split(|c: char| c.is_whitespace() || ";|&<>()".contains(c))
            .next()
            .unwrap_or_default();
        let digits = fd.strip_suffix('-').unwrap_or(fd);
        (!fd.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some(fd)
    });
    part.push_str(apart(part));
    part.extend(&chars[at..end]);
    let Some(fd) = descriptor else {
        split.unsure |= target != "/dev/null";
        return end - at;
    };
    part.push('&');
    part.push_str(fd);
    let space = chars[end..]
        .iter()
        .take_while(|c| c.is_whitespace())
        .count();
    end - at + space + 1 + fd.len()
}
