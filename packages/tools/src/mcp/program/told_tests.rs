use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::tool::ToolError;
use image::ImageFormat;
use serde_json::json;

use super::*;
use crate::mcp::fakes::{Shop, Watching};
use crate::mcp::program::report::{End, Made};
use crate::testing::picture;

fn base64(width: u32) -> String {
    STANDARD.encode(picture(ImageFormat::Png, width, 40))
}

/// What the model reads and sees of a program that printed each of `lines` over `shop`, which gave
/// `answers`, and ended for `why`.
fn told(
    lines: &[&str],
    answers: &[Value],
    why: Option<&str>,
) -> (Option<String>, String, Vec<Seen>) {
    let shop = Shop::new(None);
    shop.with(&Watching::default(), |mcp| {
        for answer in answers {
            crate::lock(&mcp.places).came("shop.album", answer);
        }
        let mut told = Told::new(mcp);
        lines.iter().for_each(|line| told.print(line));
        told.end(why)
    })
}

#[test]
fn a_picture_taken_out_of_an_answer_says_which_of_them_it_is() {
    let photos: Vec<String> = (40..44).map(base64).collect();
    let mut content = vec![json!({"type": "text", "text": "an album"})];
    content.extend((photos.iter()).map(|it| json!({"type": "image", "data": it})));
    let album = json!({ "content": content });
    // The model asked for the third by its place in the list, where the words come first.
    let (_, said, seen) = told(&[&content[2].to_string()], &[album], None);
    let place = "[picture 2, 41x40, number 2 of the 4 shop.album gave: below]";
    assert!(said.contains(place), "{said}");
    assert_eq!(seen.len(), 1);
    // One that came alone is the only one it may be.
    let alone = json!({"content": [{"type": "image", "data": photos[0]}]});
    let (_, said, _) = told(&[&photos[0]], &[alone], None);
    assert_eq!(said, "[picture 1, 40x40: below]");
}

#[test]
fn a_model_that_has_not_looked_at_what_came_is_told_once_that_it_can() {
    let album = json!({"content": [{"type": "image", "data": base64(40)}]});
    let shop = Shop::new(None);
    shop.with(&Watching::default(), |mcp| {
        let after = |line: &str, came: usize| {
            (0..came).for_each(|_| crate::lock(&mcp.places).came("shop.album", &album));
            let mut told = Told::new(mcp);
            told.print(line);
            told.end(None).1
        };
        assert_eq!(after("none came", 0), "none came");
        let said = after("16 of them", 3);
        assert!(
            said.starts_with("16 of them\n") && said.contains("3 pictures"),
            "{said}"
        );
        assert_eq!(after("16 of them", 3), "16 of them", "it knows");
    });
    let line = album.to_string();
    let (_, said, _) = told(&[&line], &[album], None);
    assert!(!said.contains("not looked"), "{said}");
}

#[test]
fn why_a_program_failed_is_held_as_an_output_is_and_the_model_sees_what_it_shows() {
    let screen = base64(80);
    let thrown = format!("the deploy failed {screen} {}", "x".repeat(200_000));
    let (why, printed, seen) = told(&["began"], &[], Some(&thrown));
    let why = why.unwrap();
    assert!(why.contains("failed [picture 1, 80x40: below]"), "{why}");
    assert!(why.len() < 50_000, "{} long", why.len());
    assert_eq!((printed.as_str(), seen.len()), ("began", 1));
    let end = End {
        why: Some(why),
        left: None,
    };
    let failed = Made::default().report(end, printed, seen);
    let Err(ToolError::Pictured(why, seen)) = failed else {
        panic!("{failed:?}");
    };
    assert!(why.starts_with("The program failed: the deploy failed"));
    assert_eq!(seen[0].name, "Picture 1");
}
