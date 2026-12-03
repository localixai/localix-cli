//! A `SKILL.md`'s YAML frontmatter, read as far as a skill's fields need: a mapping of keys to
//! plain, quoted or block scalars, to nested mappings of them, or to lists. What it cannot read as
//! YAML (an unclosed quote or bracket, a tab for indentation, a key given twice) is an error, so a
//! broken frontmatter is never half-read.

/// A YAML value, as far as it is read here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Yaml {
    Text(String),
    Null,
    Map(Vec<(String, Yaml)>),
    /// A list, or a flow collection: never what a skill's text field may be.
    Other,
}

/// The frontmatter's mapping of a `SKILL.md`'s `text`, which must open with it.
pub(crate) fn parse(text: &str) -> Result<Vec<(String, Yaml)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Err("it does not open with YAML frontmatter (---)".into());
    }
    let mut front = vec![];
    for line in lines.by_ref() {
        if line.trim_end() == "---" {
            return match block(&front, 0)? {
                Yaml::Map(fields) => Ok(fields),
                Yaml::Null => Ok(vec![]),
                Yaml::Text(_) | Yaml::Other => Err("its frontmatter is not a mapping".into()),
            };
        }
        front.push(line);
    }
    Err("its frontmatter is never closed (---)".into())
}

/// Whether `line` says nothing: blank, or a comment.
fn empty(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#')
}

/// How far `line` is indented; a tab there is an error.
fn indent(line: &str) -> Result<usize, String> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    match line.get(spaces..).unwrap_or_default().starts_with('\t') {
        true => Err("its frontmatter indents with a tab".into()),
        false => Ok(spaces),
    }
}

/// The block `lines` hold, indented `at` least: a mapping, a list, or nothing.
fn block(lines: &[&str], at: usize) -> Result<Yaml, String> {
    let Some(first) = lines.iter().position(|line| !empty(line)) else {
        return Ok(Yaml::Null);
    };
    let base = indent(lines[first])?;
    if base < at {
        return Err("its frontmatter is not indented consistently".into());
    }
    if lines[first].trim_start().starts_with('-') {
        return Ok(Yaml::Other);
    }
    let mut fields: Vec<(String, Yaml)> = vec![];
    let mut at_line = first;
    while at_line < lines.len() {
        let line = lines[at_line];
        at_line += 1;
        if empty(line) {
            continue;
        }
        if indent(line)? != base {
            return Err(format!(
                "its frontmatter is not indented consistently: {line}"
            ));
        }
        let (key, rest) = entry(line.trim())?;
        let end = (at_line..lines.len())
            .find(|&next| !empty(lines[next]) && indent(lines[next]).is_ok_and(|i| i <= base))
            .unwrap_or(lines.len());
        let value = value(rest, &lines[at_line..end], base + 1)?;
        at_line = end;
        if fields.iter().any(|(known, _)| *known == key) {
            return Err(format!("its frontmatter gives {key} twice"));
        }
        fields.push((key, value));
    }
    Ok(Yaml::Map(fields))
}

/// A `key: rest` line's key and what follows it.
fn entry(line: &str) -> Result<(String, &str), String> {
    let no_key = || format!("its frontmatter has a line that is no key: {line}");
    let (key, rest) = match line.chars().next() {
        Some(open @ ('"' | '\'')) => {
            let (key, after) = (line.get(1..).unwrap_or_default())
                .split_once(open)
                .ok_or_else(no_key)?;
            (
                key,
                after.trim_start().strip_prefix(':').ok_or_else(no_key)?,
            )
        }
        Some(_) | None => match line.split_once([':']).filter(|(_, rest)| separated(rest)) {
            Some((key, rest)) => (key.trim_end(), rest),
            None => (line.strip_suffix(':').ok_or_else(no_key)?.trim_end(), ""),
        },
    };
    Ok((key.to_string(), rest.trim_start()))
}

/// Whether what follows a `:` makes it a key's: a space, a tab, or nothing.
fn separated(after: &str) -> bool {
    after.is_empty() || after.starts_with([' ', '\t'])
}

/// The value `rest` begins on its key's line, `more` the lines indented under it.
fn value(rest: &str, more: &[&str], at: usize) -> Result<Yaml, String> {
    let rest = rest.trim_end();
    if rest.is_empty() || rest.starts_with('#') {
        return block(more, at);
    }
    // An anchor names the value for later; `!!str` says it is a text, as it would be here.
    let property = |prefix: &str| {
        let after = rest.strip_prefix(prefix)?;
        let name_end = after.find([' ', '\t']).unwrap_or(after.len());
        let (name, value) = after.split_at(name_end);
        (prefix != "!!str" || name.is_empty()).then_some(value.trim_start())
    };
    if let Some(after) = property("&").or_else(|| property("!!str")) {
        return value(after, more, at);
    }
    if let Some(style) = rest.strip_prefix(['|', '>']) {
        let folded = rest.starts_with('>');
        let keep = style.trim_start_matches(|c: char| c.is_ascii_digit());
        return Ok(Yaml::Text(scalar_block(
            more,
            folded,
            keep.starts_with('-'),
        )));
    }
    if rest.starts_with(['[', '{']) {
        return flow(rest, more);
    }
    if rest.starts_with(['\'', '"']) {
        // A quoted scalar may go on over the lines under its key: each break folds to a space.
        let lines = (more.iter())
            .map(|line| line.trim())
            .filter(|line| !line.is_empty());
        return quoted(
            &std::iter::once(rest)
                .chain(lines)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    if rest.starts_with(['&', '*', '!', '@', '`', '%']) {
        return Err(format!("its frontmatter has a value YAML reserves: {rest}"));
    }
    let mut text = plain(rest).to_string();
    for line in more.iter().filter(|line| !empty(line)) {
        text.push(' ');
        text.push_str(plain(line.trim()));
    }
    // `: ` in a plain scalar would open a mapping where YAML allows none.
    if text.split(':').skip(1).any(separated) {
        return Err(format!(
            "its frontmatter has a mapping where none may be: {text}"
        ));
    }
    Ok(match text.as_str() {
        "~" | "null" | "Null" | "NULL" => Yaml::Null,
        _ => Yaml::Text(text),
    })
}

/// A plain scalar's text, a trailing comment taken off.
fn plain(text: &str) -> &str {
    text.split_once(" #")
        .map_or(text, |(before, _)| before)
        .trim_end()
}

/// A `|` (kept) or `>` (folded) block's text; `strip` takes its last line break off.
fn scalar_block(lines: &[&str], folded: bool, strip: bool) -> String {
    let base = (lines.iter().filter(|line| !line.trim().is_empty()))
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let body: Vec<&str> = lines
        .iter()
        .map(|line| line.get(base..).unwrap_or(""))
        .collect();
    let mut text = match folded {
        true => body.join(" ").split("  ").collect::<Vec<_>>().join("\n"),
        false => body.join("\n"),
    };
    let trimmed = text.trim_end_matches('\n').len();
    text.truncate(trimmed);
    if !strip {
        text.push('\n');
    }
    text
}

/// A quoted scalar, closed on its line, with nothing after it but a comment.
fn quoted(rest: &str) -> Result<Yaml, String> {
    let unclosed = || format!("its frontmatter has an unclosed quote: {rest}");
    let (text, after) = match rest.strip_prefix('\'') {
        Some(inner) => {
            let mut text = String::new();
            let mut chars = inner.char_indices().peekable();
            loop {
                let (at, c) = chars.next().ok_or_else(unclosed)?;
                if c != '\'' {
                    text.push(c);
                } else if chars.next_if(|(_, next)| *next == '\'').is_some() {
                    text.push('\'');
                } else {
                    break (text, inner.get(at + 1..).unwrap_or_default());
                }
            }
        }
        None => {
            let close = escaped_end(rest).ok_or_else(unclosed)?;
            let source = rest.get(..=close).unwrap_or_default();
            let text: String = serde_json::from_str(source).map_err(|_error| unclosed())?;
            (text, rest.get(close + 1..).unwrap_or_default())
        }
    };
    let after = after.trim();
    match after.is_empty() || after.starts_with('#') {
        true => Ok(Yaml::Text(text)),
        false => Err(format!("its frontmatter has text after a quote: {rest}")),
    }
}

/// Where the double-quoted scalar `rest` opens closes.
fn escaped_end(rest: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in rest.char_indices().skip(1) {
        match (escaped, c) {
            (false, '\\') => escaped = true,
            (false, '"') => return Some(at),
            _ => escaped = false,
        }
    }
    None
}

/// A flow collection (`[..]`, `{..}`), which must close: never a text.
fn flow(rest: &str, more: &[&str]) -> Result<Yaml, String> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let all = std::iter::once(rest).chain(more.iter().copied());
    for c in all.flat_map(str::chars) {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth -= 1,
            (None, _) => {}
        }
        if depth < 0 {
            break;
        }
    }
    if depth != 0 || quote.is_some() {
        return Err(format!("its frontmatter has an unclosed bracket: {rest}"));
    }
    let all: Vec<&str> = std::iter::once(rest)
        .chain(more.iter().map(|l| l.trim()))
        .collect();
    Ok(flow_map(&all.join(" ")).unwrap_or(Yaml::Other))
}

/// A flow mapping of scalars, `{key: value, ...}`, with nothing after it but a comment: its
/// pairs. Anything else (a list, a nested collection) is not one.
fn flow_map(text: &str) -> Option<Yaml> {
    let inner = text.strip_prefix('{')?;
    let (mut items, mut item, mut quote) = (vec![], String::new(), None);
    let mut chars = inner.chars();
    loop {
        let c = chars.next()?;
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '[' | '{') => return None,
            (None, ',' | '}') => items.push(std::mem::take(&mut item)),
            (Some(_) | None, _) => {}
        }
        if quote.is_some() || !matches!(c, ',' | '}') {
            item.push(c);
        }
        if quote.is_none() && c == '}' {
            break;
        }
    }
    let after: String = chars.collect();
    let after = after.trim();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let mut pairs = vec![];
    for item in items
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
    {
        let (key, rest) = entry(item).ok()?;
        pairs.push((key, value(rest, &[], 0).ok()?));
    }
    Some(Yaml::Map(pairs))
}

#[cfg(test)]
#[path = "front_tests.rs"]
mod tests;
