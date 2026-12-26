use image::ImageFormat;

use super::*;
use crate::testing::{self, PDF};

const SIGHT: Sight = Sight {
    side: 2000,
    area: 2000 * 2000,
    pdf: Pdf::Taken,
};

fn base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

fn names(seen: &[Seen]) -> Vec<&str> {
    seen.iter().map(|it| it.name.as_str()).collect()
}

#[test]
fn what_a_text_holds_is_given_beside_it_under_the_name_its_word_has() {
    let mut eye = Eye::new(Some(SIGHT));
    let shot = base64(&testing::picture(ImageFormat::Png, 60, 40));
    let scan = base64(&PDF.repeat(2));
    // One that came among others keeps the number it had there, while no other has it.
    let from = |written: &str| {
        shot.starts_with(written)
            .then(|| (3, "number 3 of 9".to_owned()))
    };
    let first = eye.read(&format!("a {shot} b"), from);
    assert_eq!(first, "a [picture 3, 60x40, number 3 of 9: below] b");
    let second = eye.read(&format!("{scan} {shot} {shot}"), from);
    let one = |number| format!("[picture {number}, 60x40, number 3 of 9: below]");
    assert_eq!(
        second,
        format!("[PDF 1, 1 KB: below] {} {}", one(1), one(2))
    );
    let seen = eye.seen();
    assert_eq!(
        names(&seen),
        ["Picture 3", "Picture 1", "Picture 2", "PDF 1"]
    );
    assert_eq!(seen[3].media.data(), scan);
}

#[test]
fn what_cannot_be_seen_is_said_to_be_so_and_is_not_given() {
    let png = testing::picture(ImageFormat::Png, 60, 40);
    let zip = [b"PK\x03\x04".as_slice(), &[7; 80]].concat();
    let read = |sight, bytes: &[u8]| {
        let mut eye = Eye::new(sight);
        let said = eye.read(&base64(bytes), |_| None);
        assert!(eye.seen().is_empty(), "{said}");
        said
    };
    let blind = Some(Sight {
        pdf: Pdf::Refused,
        ..SIGHT
    });
    for (said, holds) in [
        (
            read(Some(SIGHT), &png[..png.len() / 2]),
            "a PNG picture, 1 KB: broken, or cut off",
        ),
        (
            read(Some(SIGHT), &zip),
            "a ZIP or an office file, 1 KB: a command",
        ),
        (read(None, &png), "a PNG picture, 1 KB: you see no pictures"),
        (read(blind, &PDF.repeat(2)), "a PDF, 1 KB: not shown"),
        (read(None, &PDF.repeat(2)), "a PDF, 1 KB: not shown"),
    ] {
        assert!(said.contains(holds), "{said}");
    }
}

#[test]
fn a_loop_that_prints_without_end_gives_no_more_than_there_is_room_for() {
    let mut eye = Eye::new(Some(SIGHT));
    let shot = base64(&testing::picture(ImageFormat::Png, 40, 40));
    let said: Vec<String> = (0..MOST + 2).map(|_| eye.read(&shot, |_| None)).collect();
    assert!(said[MOST - 1].contains("below"), "{}", said[MOST - 1]);
    assert!(
        said[MOST].contains("too many came before it"),
        "{}",
        said[MOST]
    );
    assert_eq!(eye.pictures.len(), MOST);
}

#[test]
fn a_whole_pages_screenshot_is_given_in_parts_while_there_are_few() {
    let page = base64(&testing::picture(ImageFormat::Png, 250, 1750));
    let sight = Sight {
        side: 500,
        area: 500 * 500,
        ..SIGHT
    };
    let shown = |count: usize| {
        let mut eye = Eye::new(Some(sight));
        let said = eye.read(&vec![page.as_str(); count].join(" "), |_| None);
        assert!(said.starts_with("[picture 1, 250x1750: below]"), "{said}");
        names(&eye.seen()).join("; ")
    };
    let part = |of| (1..=of).map(move |at| format!("Picture 1, part {at} of {of}"));
    assert_eq!(shown(1), part(3).collect::<Vec<_>>().join("; "));
    let two = "Picture 1, part 1 of 2; Picture 1, part 2 of 2; \
               Picture 2, part 1 of 2; Picture 2, part 2 of 2";
    assert_eq!(shown(2), two);
    assert_eq!(shown(3), "Picture 1; Picture 2; Picture 3");
}

#[test]
fn the_persons_own_picture_is_given_as_any_other_under_the_name_they_gave_it() {
    let own = |width, height| {
        let file = testing::picture(ImageFormat::Png, width, height);
        picture(&file).unwrap()
    };
    let sight = Sight {
        side: 500,
        area: 500 * 500,
        ..SIGHT
    };
    let given = |image: Image, sight| {
        let given = attached("page.png", image, sight);
        let shape = |(name, image): (String, Image)| (name, (image.width, image.height));
        given.into_iter().map(shape).collect::<Vec<_>>()
    };
    let (small, large) = (own(300, 200), own(1000, 800));
    assert_eq!(given(small, Some(sight)), [("page.png".into(), (300, 200))]);
    let fitted = given(large.clone(), Some(sight));
    assert!(fitted[0].1.0 <= 500 && fitted.len() == 1, "{fitted:?}");
    let parts: Vec<String> = given(own(250, 1750), Some(sight))
        .into_iter()
        .map(|it| it.0)
        .collect();
    let named = |at| format!("page.png, part {at} of 3");
    assert_eq!(parts, [named(1), named(2), named(3)]);
    // Where nothing says that the model sees, its host is the judge of the picture as it came.
    assert_eq!(given(large, None), [("page.png".into(), (1000, 800))]);
}
