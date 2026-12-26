use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use image::ImageFormat;
use serde_json::json;

use super::*;
use crate::testing::{PDF, picture};

/// `text` with each file in it named, and how many bytes each had.
fn named(text: &str) -> (String, Vec<usize>) {
    let mut sizes = vec![];
    let out = files(text, |file| {
        sizes.push(file.bytes.len());
        format!("<{}>", file.kind.name())
    });
    (out, sizes)
}

#[test]
fn a_file_is_found_however_its_base64_is_written() {
    let png = picture(ImageFormat::Png, 40, 30);
    let whole = STANDARD.encode(&png);
    let lines = |width: usize, end: &str| {
        let lines: Vec<_> = whole.as_bytes().chunks(width).collect();
        String::from_utf8(lines.join(end.as_bytes())).unwrap()
    };
    let ways = [
        whole.clone(),
        URL_SAFE_NO_PAD.encode(&png),
        whole.replace('/', "\\/"),
        lines(76, "\n"),
        lines(76, "\\n"),
        lines(64, "\n"),
    ];
    for way in ways {
        let text = format!("before {way} after\nDone.");
        let found = named(&text);
        assert_eq!(found.0, "before <a PNG picture> after\nDone.", "{way}");
        assert_eq!(found.1, [png.len()], "{way}");
    }
}

#[test]
fn files_are_found_wherever_in_an_answer_they_stand_and_the_rest_of_it_stays() {
    let (jpeg, pdf) = (picture(ImageFormat::Jpeg, 20, 20), PDF.repeat(2));
    let answer = json!({
        "content": [{"type": "image", "data": STANDARD.encode(&jpeg), "mimeType": "image/png"}],
        "scan": format!("data:application/pdf;base64,{}", STANDARD.encode(&pdf)),
        "id": 7,
    });
    let (said, sizes) = named(&answer.to_string());
    // Known by its bytes: the server said another kind.
    let kept = r#"{"content":[{"data":"<a JPEG picture>","mimeType":"image/png","type":"image"}],"id":7,"scan":"<a PDF>"}"#;
    assert_eq!(said, kept);
    assert_eq!(sizes, [jpeg.len(), pdf.len()]);
}

#[test]
fn what_only_looks_like_base64_stays_as_it_is() {
    // How every signed token begins: `{"alg":"HS256","typ":"JWT"}`.
    let begins = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9".repeat(4);
    let path = "/usr/local/share/some/long/path/of/directories/that/goes/on/and/on/to/a/file";
    let lines = "a_long_name_of_a_function_that_fills_a_whole_line_of_a_listing_x1\nnext_one\n";
    for text in [begins.as_str(), path, lines, "", "word", "/9j/short"] {
        assert_eq!(named(text), (text.to_owned(), vec![]));
    }
}

#[test]
fn a_text_that_is_a_file_and_nothing_else_is_told_from_one_that_holds_one() {
    let png = STANDARD.encode(picture(ImageFormat::Png, 40, 30));
    assert_eq!(file(&png), Some(Kind::Picture(ImageFormat::Png)));
    let address = format!("data:image/png;base64,{png}");
    assert_eq!(file(&address), Some(Kind::Picture(ImageFormat::Png)));
    assert_eq!(file(&format!("see {png}")), None);
    assert_eq!(file("a word"), None);
}
