//! Many pictures on a few sheets (B13): a host counts each picture by its size, so thirty screens
//! cost what a book does, and most are looked at to find the one that matters. Each goes smaller, its
//! number above it, on a sheet as large as the model sees, and no smaller than any model still reads.

use contracts::catalog::Sight;
use contracts::tool::{Image, Media, Seen};
use image::imageops::overlay;
use image::{Rgba, RgbaImage};

use super::Found;
use super::Kind;
use super::picture::{decoded, encoded, parts, smaller};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// The most pictures given each by itself whatever their size, a strip's parts counted too, and the
/// most pixels that more of them may come to: small ones cost little as they are.
const FEW: usize = 4;
const LIGHT: u64 = 4 << 20;
/// The most pixels of a sheet: a model that sees more is billed for each, and reads it no better.
const SHEET: u32 = 2048 * 2048;
/// The least a picture on it is, in eighths of its own size: one a model can only guess at costs a wrong
/// answer. Of 22 models 20 read every number of a screen's small print at this size, and two got one of
/// 32 wrong; at half six got some wrong, at three eighths nine of twelve (2026-12-26, CLI-042).
const EIGHTHS: u32 = 5;
/// What is left between them, and above each for its number.
const GAP: u32 = 8;
const HEAD: u32 = 28;
const GROUND: Rgba<u8> = Rgba([52, 52, 56, 255]);
const INK: Rgba<u8> = Rgba([255, 214, 0, 255]);
/// The pixels a dot of a digit is wide and high.
const DOT: u32 = 3;
/// Each digit in seven rows of five dots.
const DIGITS: [[u8; 7]; 10] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
];

/// `pictures`, each with its number, as a model with `sight` is given them.
pub(super) fn sheets(pictures: &[Found], sight: Sight) -> Vec<Seen> {
    let sum = |of: fn(&Image) -> u64| pictures.iter().map(|it| of(&it.image)).sum::<u64>();
    let pixels = |image: &Image| u64::from(image.width) * u64::from(image.height);
    if pictures.len() <= FEW || sum(pixels) <= LIGHT {
        let limit = number(FEW / pictures.len().max(1));
        return (pictures.iter())
            .flat_map(|it| alone(it, sight, limit))
            .collect();
    }
    let area = sight.area.min(SHEET);
    let sight = Sight { area, ..sight };
    let mean = |of| u32::try_from(sum(of) / pictures.len() as u64).unwrap_or(sight.side);
    let size = (mean(|it| it.width.into()), mean(|it| it.height.into()));
    let sheet = |some: &[Found]| match sheet(some, size, sight).filter(|_| some.len() > 1) {
        Some(sheet) => vec![sheet],
        None => some.iter().flat_map(|it| alone(it, sight, 1)).collect(),
    };
    let each = each(pictures.len(), size, sight);
    pictures.chunks(each).flat_map(sheet).collect()
}

/// How many of `count` pictures of this size go on a sheet: as many as are still read there, and near
/// as many on each.
fn each(count: usize, size: (u32, u32), sight: Sight) -> usize {
    let read = |some: usize| {
        let (_, cell) = grid(number(some), size, sight);
        u64::from(cell.0) * 8 >= u64::from(size.0) * u64::from(EIGHTHS)
    };
    let (mut lo, mut hi) = (1usize, count.max(1));
    if !read(lo) {
        return count.div_ceil(count);
    }
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if read(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    count.div_ceil(count.div_ceil(lo))
}

fn number(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

/// `it` by itself: a strip in parts, where there may be more than one.
fn alone(it: &Found, sight: Sight, limit: u32) -> Vec<Seen> {
    let seen = |part: String, image: Image| Seen {
        name: format!("Picture {}{part}", it.number),
        media: Media::Picture(image),
    };
    let strip = it.strip.as_ref().filter(|_| limit > 1);
    let Some(parts) = strip.and_then(|file| parts(file, sight, limit)) else {
        return vec![seen(String::new(), it.image.clone())];
    };
    let count = parts.len();
    let named = |(at, part)| seen(format!(", part {at} of {count}"), part);
    (1..=count).zip(parts).map(named).collect()
}

/// The columns in which `count` pictures of this size are largest on a sheet, and their size there.
fn grid(count: u32, (width, height): (u32, u32), sight: Sight) -> (u32, (u32, u32)) {
    let high = |wide: u32| {
        u32::try_from(u64::from(wide) * u64::from(height) / u64::from(width.max(1)))
            .unwrap_or(height)
    };
    let largest = |columns: u32| {
        let rows = u64::from(count.div_ceil(columns));
        let cols = u64::from(columns);
        let fits = |wide: u32| {
            let across = cols * u64::from(wide.saturating_add(GAP));
            let down = rows * u64::from(high(wide).saturating_add(GAP + HEAD));
            across.max(down) <= u64::from(sight.side) && across * down <= u64::from(sight.area)
        };
        let (mut lo, mut hi) = (1u32, width.max(1));
        if !fits(lo) {
            return (columns, (1, high(1)));
        }
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        (columns, (lo, high(lo)))
    };
    let all = (1..=count).rev().map(largest);
    (all.max_by_key(|(_, (wide, _))| *wide)).unwrap_or((1, (width, height)))
}

/// `pictures` on one sheet; `None` if one cannot be put there.
fn sheet(pictures: &[Found], size: (u32, u32), sight: Sight) -> Option<Seen> {
    let count = number(pictures.len());
    let (columns, cell) = grid(count, size, sight);
    let step = (cell.0 + GAP, cell.1 + GAP + HEAD);
    let (across, down) = (columns * step.0, count.div_ceil(columns) * step.1);
    let mut sheet = RgbaImage::from_pixel(across, down, GROUND);
    for (at, it) in (0..).zip(pictures) {
        let (x, y) = (at % columns * step.0 + GAP / 2, at / columns * step.1);
        written(&mut sheet, it.number, (x, y + GAP / 2));
        let bytes = STANDARD.decode(&it.image.data).ok()?;
        let (picture, _) = decoded(&bytes, Kind::of(&bytes)?.pictured()?)?;
        overlay(
            &mut sheet,
            &smaller(picture, cell),
            x.into(),
            (y + HEAD).into(),
        );
    }
    let ends = [pictures.first()?, pictures.last()?].map(|it| it.number.to_string());
    Some(Seen {
        name: format!(
            "Pictures {} on one sheet, each made smaller, its number above it (shown alone, one is \
             shown whole)",
            ends.join(" to ")
        ),
        media: Media::Picture(encoded(&sheet)?),
    })
}

/// `number` drawn at `place`, as much of it as there is room for.
fn written(sheet: &mut RgbaImage, number: usize, (x, y): (u32, u32)) {
    let mut left = x;
    for digit in number.to_string().bytes() {
        let rows = DIGITS[usize::from(digit - b'0')];
        for (row, dots) in (0..).zip(rows) {
            for column in (0..5).filter(|column| dots >> (4 - column) & 1 == 1) {
                for at in 0..DOT * DOT {
                    let across = left + column * DOT + at % DOT;
                    let down = y + row * DOT + at / DOT;
                    if let Some(pixel) = sheet.get_pixel_mut_checked(across, down) {
                        *pixel = INK;
                    }
                }
            }
        }
        left += 6 * DOT;
    }
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
