//! A long choice in tabs: its rows in consecutive groups (a provider's models), the rows of one
//! listed at a time. Tab and Shift+Tab go round them, and each keeps its marker; a search counts
//! each tab's matches, and goes to the tab of the best one when the tab shown has none.
//!
//! ```text
//!   OpenAI 36 · [OpenRouter 288] · Anthropic 15
//! ```
//!
//! Groups in sections are listed a section a line, each named:
//!
//! ```text
//!   Cloud: OpenAI 36 · [OpenRouter 288]
//!   Local: Ollama 3 · llama.cpp 1
//! ```
//!
//! A group with no rows is no tab: it is what its section says of itself
//! (`Local: none running`).

use std::ops::Range;

use ratatui::text::{Line, Span};

use crate::printable::printable;
use crate::style;
use crate::wrap::{NO_BREAK, wrap};

pub(super) struct Tabs {
    tabs: Vec<Tab>,
    /// The tab shown.
    at: usize,
    /// A section with no rows, and what is said of it.
    notes: Vec<(String, String)>,
}

struct Tab {
    name: String,
    /// What it is one of; empty for none.
    section: String,
    /// Its rows, as positions in the whole list.
    rows: Range<usize>,
    /// Its marker when it was left.
    mark: Option<usize>,
}

impl Tabs {
    /// `groups` over a list of `rows`, shown on the tab of `marked`; `None` when no group has
    /// rows. One group is a tab too: it names whose the rows are. Rows past the groups are the
    /// last one's.
    pub(super) fn new(groups: &[protocol::Group], rows: usize, marked: usize) -> Option<Self> {
        let (mut tabs, mut notes): (Vec<Tab>, _) = (vec![], vec![]);
        let mut start = 0;
        for group in groups {
            let end = (start + group.rows).min(rows);
            if end > start {
                tabs.push(Tab {
                    name: group.name.clone(),
                    section: group.section.clone(),
                    rows: start..end,
                    mark: None,
                });
            } else if !group.section.is_empty() {
                notes.push((group.section.clone(), group.name.clone()));
            }
            start = end;
        }
        tabs.last_mut()?.rows.end = rows;
        let mut tabs = Self { tabs, at: 0, notes };
        tabs.show(marked);
        Some(tabs)
    }

    /// Whether there is another tab to switch to.
    pub(super) fn several(&self) -> bool {
        self.tabs.len() > 1
    }

    /// Whether `row` is one of the tab shown.
    pub(super) fn holds(&self, row: usize) -> bool {
        self.tabs[self.at].rows.contains(&row)
    }

    /// The tab of `row` shown, with `row` its marker.
    pub(super) fn show(&mut self, row: usize) {
        if let Some(at) = self.tabs.iter().position(|tab| tab.rows.contains(&row)) {
            self.at = at;
            self.tabs[at].mark = Some(row);
        }
    }

    /// The next tab shown (or the one before), the one left marked at `from`: the marker it had
    /// when it was left, if it was.
    pub(super) fn step(&mut self, forward: bool, from: usize) -> Option<usize> {
        self.tabs[self.at].mark = Some(from);
        let count = self.tabs.len();
        self.at = match forward {
            true => (self.at + 1) % count,
            false => (self.at + count - 1) % count,
        };
        self.tabs[self.at].mark
    }

    /// Each tab named with how many of `listed` are its rows, the one shown in brackets.
    pub(super) fn render(&self, listed: &[usize], width: usize) -> Vec<Line<'static>> {
        let indent = Line::from("  ");
        let mut lines = vec![];
        let mut line = Line::default();
        let mut before: Option<&str> = None;
        for (at, tab) in self.tabs.iter().enumerate() {
            let section = tab.section.as_str();
            if before == Some(section) {
                line.spans.push(Span::styled(" · ", style::dim()));
            } else {
                // A new section starts a line of its own, named.
                if before.is_some() {
                    lines.extend(wrap(&std::mem::take(&mut line), width, &indent, &indent));
                }
                if !section.is_empty() {
                    let section = format!("{}: ", printable(section));
                    line.spans.push(Span::styled(section, style::dim()));
                }
            }
            before = Some(section);
            let count = (listed.iter()).filter(|row| tab.rows.contains(row)).count();
            // One tab is one word to the wrap: a row too narrow breaks between tabs, never
            // between a provider and its count.
            let words = format!("{} {count}", printable(&tab.name));
            let words: String = words
                .chars()
                .map(|c| if c == ' ' { NO_BREAK } else { c })
                .collect();
            line.spans.push(match at == self.at {
                true => Span::styled(format!("[{words}]"), style::bold()),
                false => Span::styled(words, style::dim()),
            });
        }
        lines.extend(wrap(&line, width, &indent, &indent));
        for (section, note) in &self.notes {
            let note = format!("{}: {}", printable(section), printable(note));
            let note = Line::from(Span::styled(note, style::dim()));
            lines.extend(wrap(&note, width, &indent, &indent));
        }
        lines
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
