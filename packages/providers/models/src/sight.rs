//! What a model sees (A4, B13): whether it takes a picture and a PDF is models.dev's to say, how
//! large a picture it sees no catalog says. So it is here, for the families that see another size than
//! the one all do (`provider_kit::sight`), each with where it is from. "Read" is a chart of digits 5 to
//! 22 pixels high that 27 families were sent, 1,092 to 4,096 pixels a side and 2,576 by 940
//! (2026-12-25, CLI-042).

use contracts::catalog::{Pdf, Sight};
use provider_kit::sight::{AREA, SIDE};

use crate::types::Model;

/// A family by what its models' names have in them, the longest side of a picture and the most pixels.
type Family = (&'static str, u32, u32);

/// The first a name has in it is its family.
const FAMILIES: [Family; 11] = [
    // Anthropic's documentation: 1,568 pixels a side and as many patches of 28 × 28, then 2,576 and
    // 4,784 (from 4.7 on).
    ("claude-opus-4-7", 2576, 4784 * 28 * 28),
    ("claude-opus-4-8", 2576, 4784 * 28 * 28),
    ("claude-haiku-4", 1568, 1568 * 28 * 28),
    ("claude-sonnet-4", 1568, 1568 * 28 * 28),
    ("claude-opus-4", 1568, 1568 * 28 * 28),
    ("claude-", 2576, 4784 * 28 * 28),
    // Read at any size and billed by the pixel: 4,900 tokens for so many.
    ("gpt-", 4096, 2048 * 2048),
    // Read up to 2,576 a side for the same 1,120 tokens.
    ("gemini-", 2576, 2048 * 2048),
    // Read up to 3,072 a side.
    ("kimi-", 3072, 2048 * 2048),
    // 1,024 tokens at most: past 1,300 a side the smallest digits are lost.
    ("deepseek-", 2576, 1300 * 1300),
    // Alone in making a wide picture smaller for its width.
    ("istral-", 1540, 1540 * 1540),
];
/// What `model`, `id` to its host, sees; `None` for one that only reads. One of no family here, a new
/// one too, is given the size every model sees.
pub(crate) fn of(id: &str, model: &Model) -> Option<Sight> {
    let name = id
        .rsplit('/')
        .next()
        .unwrap_or(id)
        .to_ascii_lowercase()
        .replace('.', "-");
    let family = FAMILIES.iter().find(|(part, ..)| name.contains(part));
    let (side, area) = family.map_or((SIDE, AREA), |(_, side, area)| (*side, *area));
    let pdf = match model.takes("application/pdf") {
        true => Pdf::Taken,
        false => Pdf::Refused,
    };
    (model.takes("image")).then_some(Sight { side, area, pdf })
}

#[cfg(test)]
#[path = "sight_tests.rs"]
mod tests;
