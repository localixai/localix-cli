//! A loop in what a model wrote: the same few words over and over (`the closure — hmm — the
//! visit — the closure — hmm —`) until the output limit ends it. Sent back as the model's own
//! reasoning, a loop fills the context, is paid for on every request after, and draws the model
//! into the next one: it is left out of what goes back (`carry`).
//!
//! Measured on 10,709 saved replies' reasoning: every loop a compressor finds (141, all of one
//! model) is found, and nothing in any other model's.

use std::collections::HashMap;
use std::ops::Range;

/// The words in a row that are judged together.
const WINDOW: usize = 400;
/// The most different words among them in a loop. Reasoning that goes on has over a hundred.
const DISTINCT: usize = 30;

/// `text` with each of its loops left out, `…` in its place; `None` when it has none.
pub(crate) fn unlooped(text: &str) -> Option<String> {
    let loops = loops(text);
    if loops.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut from = 0;
    for found in loops {
        out.push_str(text.get(from..found.start).unwrap_or(""));
        out.push('…');
        from = found.end;
    }
    out.push_str(text.get(from..).unwrap_or(""));
    Some(out)
}

/// Where `text` loops, in bytes: each run of windows with few different words.
fn loops(text: &str) -> Vec<Range<usize>> {
    let words = words(text);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, (_, word)) in words.iter().enumerate() {
        *counts.entry(word).or_default() += 1;
        if let Some((_, left)) = at.checked_sub(WINDOW).and_then(|left| words.get(left))
            && let Some(count) = counts.get_mut(left)
        {
            *count -= 1;
            if *count == 0 {
                counts.remove(left);
            }
        }
        let Some(first) = (at + 1).checked_sub(WINDOW) else {
            continue;
        };
        if counts.len() > DISTINCT {
            continue;
        }
        match found.last_mut() {
            Some(last) if first <= last.end => last.end = at + 1,
            _ => found.push(first..at + 1),
        }
    }
    (found.into_iter())
        .filter_map(|run| within(words.get(run)?))
        .collect()
}

/// The loop itself in a run of `words`, in bytes. A window takes in the few words before the
/// loop and after it too, often what the model concluded: at either end, words as far as one said
/// once or twice in the whole run are not the loop's.
fn within(words: &[(Range<usize>, &str)]) -> Option<Range<usize>> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (_, word) in words {
        *counts.entry(word).or_default() += 1;
    }
    let rare = |(_, word): &(Range<usize>, &str)| counts.get(word).is_none_or(|&said| said <= 2);
    let (head, _) = words.split_at_checked(DISTINCT)?;
    let (_, tail) = words.split_at_checked(words.len() - DISTINCT)?;
    let first = head.iter().rposition(rare).map_or(0, |at| at + 1);
    let kept = tail.iter().position(rare).map_or(0, |at| DISTINCT - at);
    let (start, _) = words.get(first)?;
    let (end, _) = words.get(words.len() - kept - 1)?;
    Some(start.start..end.end)
}

/// The words of `text` and where each is. Only what holds two letters or more is one: a grid of
/// numbers or of single signs repeats itself and is no loop.
fn words(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut words = Vec::new();
    let mut from = 0;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        if word.chars().filter(|c| c.is_alphabetic()).count() >= 2 {
            words.push((from..from + word.len(), word));
        }
        from += piece.len();
    }
    words
}

#[cfg(test)]
#[path = "repeat_tests.rs"]
mod tests;
