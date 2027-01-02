//! A picture as a model is given it: read whole, so a broken one is known before a host refuses the
//! request for it, upright, no larger than the model sees, and no heavier than it need be, as every
//! request of the task sends it again.

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::catalog::Sight;
use contracts::tool::Image;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, overlay};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Limits, Rgba, RgbaImage};

/// The largest picture's file a person attaches.
pub const MAX_BYTES: u64 = 8 << 20;
/// The most memory one takes to be read: some 80 million pixels.
const MEMORY: u64 = 320 << 20;
/// Past it a file is written again, smaller.
const HEAVY: usize = 1 << 20;
/// The least side a host takes.
const LEAST: u32 = 32;
const QUALITY: u8 = 90;
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
/// What of a part of a strip the next one has too, so that no line of it is cut in both.
const LAP: u32 = 48;

/// The picture a person's file `bytes` holds, as it came; `None` when it is not a PNG, JPEG, GIF or
/// WebP that can be read.
#[must_use]
pub fn picture(bytes: &[u8]) -> Option<Image> {
    let format = super::Kind::of(bytes)?.pictured()?;
    let (picture, _) = decoded(bytes, format)?;
    Some(made(format, bytes, (picture.width(), picture.height())))
}

/// `file`, of `format`, as a request holds a picture.
fn made(format: ImageFormat, file: &[u8], (width, height): (u32, u32)) -> Image {
    Image {
        media_type: format.to_mime_type().to_owned(),
        data: STANDARD.encode(file),
        width,
        height,
    }
}

/// The picture `bytes` hold as a model with `sight` is given it, and the size it came in.
pub(super) fn fitted(
    bytes: &[u8],
    format: ImageFormat,
    sight: Sight,
) -> Option<(Image, (u32, u32))> {
    let (picture, orientation) = decoded(bytes, format)?;
    let came @ (width, height) = (picture.width(), picture.height());
    let most = most(came, sight);
    let plain = matches!(format, ImageFormat::Png | ImageFormat::Jpeg);
    let upright = orientation == Orientation::NoTransforms;
    let whole = width.min(height) >= LEAST && width <= most.0 && height <= most.1;
    if whole && plain && upright && bytes.len() <= HEAVY {
        return Some((made(format, bytes, came), came));
    }
    encoded(&smaller(picture, most)).map(|image| (image, came))
}

/// The widest and the highest a picture of this shape is to `sight`.
fn most((width, height): (u32, u32), sight: Sight) -> (u32, u32) {
    let side = |own: u32, other: u32| {
        let squared = u64::from(sight.area) * u64::from(own) / u64::from(other.max(1));
        u32::try_from(squared.isqrt()).map_or(sight.side, |most| most.min(sight.side))
    };
    (side(width, height), side(height, width))
}

/// Whether `sight` has a picture of this size nearly as large as it is: no less than three quarters.
fn near(size: (u32, u32), sight: Sight) -> bool {
    let most = most(size, sight);
    let near = |most: u32, own: u32| most.saturating_mul(4) >= own.saturating_mul(3);
    near(most.0, size.0) && near(most.1, size.1)
}

/// Whether a picture of this size is a strip, as a whole page's screenshot is, which made as small as
/// `sight` has it could not be read: of six models three read nothing of one 1,440 by 9,000, and one
/// made the numbers up (CLI-042).
pub(super) fn strip(size @ (width, height): (u32, u32), sight: Sight) -> bool {
    width.max(height) >= width.min(height).saturating_mul(2) && !near(size, sight)
}

/// The strip `file` in parts, from its start to its end: the fewest that are nearly as large as they
/// came, and at most `limit`.
pub(super) fn parts(file: &[u8], sight: Sight, limit: u32) -> Option<Vec<Image>> {
    let (picture, _) = decoded(file, super::Kind::of(file)?.pictured()?)?;
    let (width, height) = (picture.width(), picture.height());
    let step = |count: u32| width.max(height).div_ceil(count);
    let size = |count: u32| match height > width {
        true => (width, step(count) + LAP),
        false => (step(count) + LAP, height),
    };
    let count = (2..limit).find(|count| near(size(*count), sight));
    let count = count.unwrap_or(limit);
    let (wide, high) = size(count);
    let most = most((wide, high), sight);
    let part = |at: u32| {
        let (x, y) = match height > width {
            true => (0, at * step(count)),
            false => (at * step(count), 0),
        };
        encoded(&smaller(picture.crop_imm(x, y, wide, high), most))
    };
    (0..count).map(part).collect()
}

/// The picture whose file `bytes` are, upright, and how it lay in its file; `None` for one that is
/// broken, cut off, or takes more memory than there is for it.
pub(super) fn decoded(bytes: &[u8], format: ImageFormat) -> Option<(DynamicImage, Orientation)> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MEMORY);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some((picture, orientation))
}

/// `picture` as large as `width` by `height` holds it whole, on white where it lets through, and no
/// side of it less than a host takes.
pub(super) fn smaller(picture: DynamicImage, (width, height): (u32, u32)) -> RgbaImage {
    let picture = match picture.width() > width || picture.height() > height {
        true => picture.resize(width, height, FilterType::CatmullRom),
        false => picture,
    };
    let (width, height) = (picture.width().max(LEAST), picture.height().max(LEAST));
    let mut ground = RgbaImage::from_pixel(width, height, WHITE);
    overlay(&mut ground, &picture.into_rgba8(), 0, 0);
    ground
}

pub(super) fn encoded(picture: &RgbaImage) -> Option<Image> {
    let mut file = vec![];
    let (width, height) = picture.dimensions();
    let pixels = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    let mut rgb = Vec::with_capacity(pixels.checked_mul(3)?);
    for pixel in picture.pixels() {
        rgb.extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
    }
    JpegEncoder::new_with_quality(&mut file, QUALITY)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(made(ImageFormat::Jpeg, &file, (width, height)))
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
