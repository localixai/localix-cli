//! Motion in the live area, in the terminal's own palette (dim, plain, bold), so its theme picks
//! the shades: a light passing over a word while the model works (`shimmer`), and rows that came
//! into view coming up from dim (`faded`). Only the live area moves; what is printed into the
//! scrollback is printed as it stays. With `"motion": false` in the person's settings nothing
//! moves, and nothing else changes.

use std::time::{Duration, Instant};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

/// Whether the live area moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Motion {
    #[default]
    On,
    Off,
}

/// How long the light takes to cross a word, from before its first character to past its last.
const SWEEP: Duration = Duration::from_millis(1600);
/// How far from the light a character is still lit, plain rather than dim.
const HALO: usize = 2;
/// How long a row that came into view stays dim: two frames.
pub(crate) const FADE: Duration = Duration::from_millis(160);
/// Frame quantization step matching the TUI render tick (`80 ms`) without importing `drawing`.
const TICK_MS: u128 = 80;

impl Motion {
    pub(crate) fn of(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }

    /// `text` in `style`, a light passing over it since `since`: the character under the light
    /// bold, those beside it plain, the rest dim. Still, it is plain.
    pub(crate) fn shimmer(
        self,
        text: &str,
        style: Style,
        since: Instant,
        now: Instant,
    ) -> Vec<Span<'static>> {
        if self == Self::Off {
            return vec![Span::styled(text.to_owned(), style)];
        }
        let chars: Vec<char> = text.chars().collect();
        let across = chars.len() + 2 * HALO;
        let period = SWEEP.as_millis();
        // Quantize to frame boundaries so sub-frame events don't produce spurious shimmer diffs.
        let elapsed = now.saturating_duration_since(since).as_millis() / TICK_MS * TICK_MS;
        let into = elapsed % period;
        let steps = u128::try_from(across).unwrap_or(u128::MAX);
        let light = usize::try_from(into * steps / period).unwrap_or(0);
        let mut spans: Vec<Span<'static>> = vec![];
        for (at, c) in chars.into_iter().enumerate() {
            let lit = match (at + HALO).abs_diff(light) {
                0 => style.add_modifier(Modifier::BOLD),
                near if near <= HALO => style,
                _ => style.add_modifier(Modifier::DIM),
            };
            match spans.last_mut() {
                Some(last) if last.style == lit => last.content.to_mut().push(c),
                Some(_) | None => spans.push(Span::styled(c.to_string(), lit)),
            }
        }
        spans
    }

    /// `row` as it shows `age` after it came into view: dim at first, then as it is.
    pub(crate) fn faded(self, mut row: Line<'static>, age: Duration) -> Line<'static> {
        if self == Self::Off || age >= FADE {
            return row;
        }
        for span in &mut row.spans {
            span.style = span.style.add_modifier(Modifier::DIM);
        }
        row
    }
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;
