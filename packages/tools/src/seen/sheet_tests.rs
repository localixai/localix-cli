use contracts::catalog::Pdf;
use image::ImageFormat;

use super::*;
use crate::testing;

fn sight(side: u32, area: u32) -> Sight {
    let pdf = Pdf::Refused;
    Sight { side, area, pdf }
}

/// `count` pictures `width` by `height`, numbered from 1.
fn pictures(count: usize, width: u32, height: u32) -> Vec<Found> {
    let file = testing::picture(ImageFormat::Jpeg, width, height);
    let image = Image {
        media_type: "image/jpeg".into(),
        data: STANDARD.encode(file),
        width,
        height,
    };
    let found = |number| Found {
        number,
        image: image.clone(),
        strip: None,
    };
    (1..=count).map(found).collect()
}

/// The name of each and its size.
fn made(seen: &[Seen]) -> Vec<(&str, (u32, u32))> {
    let size = |it: &Seen| match &it.media {
        Media::Picture(image) => (image.width, image.height),
        Media::Pdf(_) => panic!("no PDF was given"),
    };
    (seen.iter())
        .map(|it| (it.name.as_str(), size(it)))
        .collect()
}

const LARGE: Sight = Sight {
    side: 4096,
    area: 2048 * 2048,
    pdf: Pdf::Refused,
};

#[test]
fn a_few_and_small_ones_are_given_each_by_itself() {
    for (count, side) in [(4, 1200), (12, 300)] {
        let seen = sheets(&pictures(count, side, side), LARGE);
        assert_eq!(seen.len(), count);
        assert_eq!(made(&seen)[2], ("Picture 3", (side, side)));
    }
}

#[test]
fn many_go_on_one_sheet_as_large_as_the_model_sees_each_with_its_number() {
    let seen = sheets(&pictures(6, 1178, 1440), LARGE);
    let [(name, (width, height))] = made(&seen)[..] else {
        panic!("one sheet: {:?}", made(&seen));
    };
    assert!(name.starts_with("Pictures 1 to 6 on one sheet"), "{name}");
    let area = u64::from(width) * u64::from(height);
    assert!(area > 4_000_000 && area < 4_250_000, "{width}x{height}");
    // The number above the fourth, in the second of three rows of two: some of its strip is ink.
    let Media::Picture(image) = &seen[0].media else {
        panic!("a picture");
    };
    let sheet = image::load_from_memory(&STANDARD.decode(&image.data).unwrap()).unwrap();
    let sheet = sheet.into_rgb8();
    let (cell, row) = (width / 2, height / 3);
    let ink = |x: u32, y: u32| {
        let strip = (x..x + 18).flat_map(|x| (y..y + HEAD).map(move |y| (x, y)));
        strip
            .filter(|(x, y)| sheet.get_pixel(*x, *y)[0] > 200)
            .count()
    };
    assert!(ink(cell + GAP / 2, row) > 40, "a digit is there");
    assert_eq!(ink(cell + cell / 2, row), 0, "and nothing beside it");
}

#[test]
fn a_model_that_sees_less_at_once_is_given_fewer_a_sheet_and_none_too_small_to_read() {
    let screens = |count, sight| each(count, (1280, 900), sight);
    let claude = sight(2576, 4784 * 784);
    let usual = sight(2576, 1568 * 1568);
    let least = sight(1540, 1540 * 1540);
    assert_eq!(
        [LARGE, claude, usual, least].map(|it| screens(16, it)),
        [8, 6, 4, 2]
    );
    // No more than there are, and near as many on each.
    assert_eq!((screens(5, LARGE), screens(9, LARGE)), (5, 5));
}

#[test]
fn one_left_over_is_no_sheet() {
    let seen = sheets(&pictures(5, 1280, 900), sight(1540, 1540 * 1540));
    let names = made(&seen).into_iter().map(|(name, _)| name);
    let starts = ["Pictures 1 to 2", "Pictures 3 to 4", "Picture 5"];
    assert!(
        names
            .zip(starts)
            .all(|(name, start)| name.starts_with(start))
    );
    assert_eq!(seen.len(), 3);
}

#[test]
fn pictures_of_every_shape_keep_theirs() {
    let mut mixed = pictures(3, 1600, 400);
    mixed.extend(pictures(3, 400, 1600).into_iter().map(|it| Found {
        number: it.number + 3,
        ..it
    }));
    mixed.extend(pictures(3, 2000, 2000).into_iter().map(|it| Found {
        number: it.number + 6,
        ..it
    }));
    let seen = sheets(&mixed, LARGE);
    let names = made(&seen).into_iter().map(|(name, _)| name);
    let starts = ["Pictures 1 to 3", "Pictures 4 to 6", "Pictures 7 to 9"];
    assert!(
        names
            .zip(starts)
            .all(|(name, start)| name.starts_with(start))
    );
    assert_eq!(seen.len(), 3);
}
