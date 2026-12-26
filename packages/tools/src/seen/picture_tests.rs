use contracts::catalog::Pdf;
use image::{ImageBuffer, RgbImage};

use super::*;
use crate::testing;

const SIGHT: Sight = Sight {
    side: 400,
    area: 90_000,
    pdf: Pdf::Refused,
};

/// The pixels of a picture given to a model.
fn read(image: &Image) -> RgbImage {
    let bytes = STANDARD.decode(&image.data).unwrap();
    image::load_from_memory(&bytes).unwrap().into_rgb8()
}

#[test]
fn a_picture_the_model_sees_whole_goes_as_its_file_is() {
    for format in [ImageFormat::Png, ImageFormat::Jpeg] {
        let file = testing::picture(format, 300, 200);
        let (image, came) = fitted(&file, format, SIGHT).unwrap();
        assert_eq!((image.width, image.height, came), (300, 200, (300, 200)));
        assert_eq!(image.data, STANDARD.encode(&file));
        assert_eq!(image.media_type, format.to_mime_type());
    }
}

#[test]
fn a_larger_one_is_made_as_large_as_the_model_sees_and_keeps_its_shape() {
    // Held by its longer side, then by its pixels.
    for (size, made) in [((1600, 200), (400, 50)), ((900, 900), (300, 300))] {
        let file = testing::picture(ImageFormat::Png, size.0, size.1);
        let (image, came) = fitted(&file, ImageFormat::Png, SIGHT).unwrap();
        assert_eq!(((image.width, image.height), came), (made, size));
        assert_eq!(read(&image).dimensions(), made);
    }
}

#[test]
fn a_kind_not_every_host_takes_goes_as_one_they_do() {
    for format in [ImageFormat::Gif, ImageFormat::WebP] {
        let file = testing::picture(format, 60, 40);
        let (image, _) = fitted(&file, format, SIGHT).unwrap();
        assert_eq!(image.media_type, "image/jpeg", "{format:?}");
        assert_eq!(read(&image).dimensions(), (60, 40));
    }
}

#[test]
fn a_broken_one_is_none_and_never_reaches_a_host() {
    let file = testing::picture(ImageFormat::Png, 60, 40);
    let mut wrong = file.clone();
    let middle = wrong.len() / 2;
    wrong[middle] ^= 0xff;
    for broken in [&file[..file.len() / 2], &wrong, b"\x89PNG\r\n\x1a\n"] {
        assert!(fitted(broken, ImageFormat::Png, SIGHT).is_none());
    }
    assert!(picture(b"a text").is_none());
    assert!(picture(&file).is_some());
}

#[test]
fn one_that_lets_through_lies_on_white_and_one_too_small_for_a_host_is_given_room() {
    let clear: RgbaImage = ImageBuffer::from_pixel(8, 40, Rgba([0, 0, 0, 0]));
    let mut file = Cursor::new(vec![]);
    clear.write_to(&mut file, ImageFormat::Png).unwrap();
    let (image, came) = fitted(file.get_ref(), ImageFormat::Png, SIGHT).unwrap();
    assert_eq!(((image.width, image.height), came), ((LEAST, 40), (8, 40)));
    assert!(read(&image).pixels().all(|pixel| pixel.0 == [255; 3]));
}

#[test]
fn a_photo_taken_on_its_side_stands_upright() {
    // An Exif block that says it lies on its left side, put after a JPEG's first two bytes.
    let tiff = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let length = u16::try_from(tiff.len() + 2).unwrap().to_be_bytes();
    let file = testing::picture(ImageFormat::Jpeg, 80, 40);
    let turned = [&file[..2], b"\xff\xe1", &length, tiff, &file[2..]].concat();
    let (image, came) = fitted(&turned, ImageFormat::Jpeg, SIGHT).unwrap();
    assert_eq!(((image.width, image.height), came), ((40, 80), (40, 80)));
}

#[test]
fn a_strip_is_cut_into_the_fewest_parts_that_show_it_nearly_whole() {
    let file = testing::picture(ImageFormat::Png, 360, 2250);
    let sight = |side, area| Sight {
        side,
        area,
        ..SIGHT
    };
    for (sight, count) in [
        (sight(1024, 512 * 512), 2),
        (sight(644, 484 * 484), 3),
        (sight(644, 325 * 325), 4),
    ] {
        let parts = parts(&file, sight, 4).unwrap();
        assert_eq!(parts.len(), count, "{sight:?}");
        // How far down the page a part's first and last rows are, of 255: the green of the picture.
        let ends = parts.iter().map(|part| {
            let pixels = read(part);
            let row = |y| pixels.get_pixel(part.width / 2, y)[1];
            (row(0), row(part.height - 1))
        });
        let ends: Vec<(u8, u8)> = ends.collect();
        assert!(
            ends[0].0 < 3 && ends[count - 1].1 > 251,
            "all of it: {ends:?}"
        );
        for two in ends.windows(2) {
            let (end, next) = (two[0].1, two[1].0);
            assert!(next < end && end - next < 9, "a line in both: {ends:?}");
        }
    }
    // One that lies is cut across.
    let file = testing::picture(ImageFormat::Png, 2250, 250);
    let across = parts(&file, sight(644, 392 * 392), 4).unwrap();
    assert_eq!(across.len(), 3);
    assert!(across.iter().all(|part| part.width > part.height));
}

#[test]
fn only_a_long_picture_the_model_would_have_small_is_a_strip() {
    let sight = Sight {
        side: 2576,
        area: 4784 * 784,
        ..SIGHT
    };
    for (size, long) in [
        ((1440, 9000), true),
        ((9000, 1000), true),
        // As large as a model sees it, or nearly; a large screen's, which is no strip.
        ((800, 2400), false),
        ((1440, 3000), false),
        ((3840, 2160), false),
    ] {
        assert_eq!(strip(size, sight), long, "{size:?}");
    }
}
