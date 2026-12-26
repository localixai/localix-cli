use image::ImageFormat;

use super::*;
use crate::testing::{PDF, picture};

/// What comes of `bytes` that come `size` at a time: the text that went on at once, and the pieces
/// at the end, those of text next to one another joined.
fn told(bytes: &[u8], size: usize) -> (Vec<u8>, Vec<Piece>) {
    let mut stream = Stream::default();
    let mut text = vec![];
    for some in bytes.chunks(size) {
        text.extend_from_slice(&stream.push(some));
    }
    let mut pieces: Vec<Piece> = vec![];
    for piece in stream.pieces() {
        match (pieces.last_mut(), piece) {
            (Some(Piece::Text(before)), Piece::Text(more)) => before.extend(more),
            (_, piece) => pieces.push(piece),
        }
    }
    (text, pieces)
}

#[test]
fn files_printed_between_words_are_told_apart_however_the_bytes_come() {
    let (png, jpeg) = (
        picture(ImageFormat::Png, 30, 20),
        picture(ImageFormat::Jpeg, 30, 20),
    );
    let gif = picture(ImageFormat::Gif, 30, 20);
    let printed = [
        b"--- a.png\n".as_slice(),
        &png,
        b"\n--- b.jpg\n",
        &jpeg,
        &gif,
        b"--- c.pdf\n",
        PDF,
        b"done\n",
    ]
    .concat();
    let end = PDF.len() - 1;
    let pieces = [
        Piece::File(Kind::Picture(ImageFormat::Png), png),
        Piece::Text(b"\n--- b.jpg\n".into()),
        Piece::File(Kind::Picture(ImageFormat::Jpeg), jpeg),
        Piece::File(Kind::Picture(ImageFormat::Gif), gif),
        Piece::Text(b"--- c.pdf\n".into()),
        Piece::File(Kind::Pdf, PDF[..end].into()),
        Piece::Text(b"\ndone\n".into()),
    ];
    for size in [1, 2, 7, 64, 1000, printed.len()] {
        let (text, rest) = told(&printed, size);
        assert_eq!(text, b"--- a.png\n", "{size} at a time");
        assert_eq!(rest, pieces, "{size} at a time");
    }
}

#[test]
fn text_goes_on_as_it_comes_whatever_it_speaks_of() {
    let said = "Rust 50% done\nGIF89a is how a GIF begins, GIF87a too\n%PDF is a mark\nRIFF\nG";
    for size in [1, 3, said.len()] {
        let (text, rest) = told(said.as_bytes(), size);
        let held: Vec<u8> = (rest.into_iter())
            .flat_map(|piece| match piece {
                Piece::Text(text) => text,
                Piece::File(kind, _) => panic!("{kind:?} in a text"),
            })
            .collect();
        let all = [text.as_slice(), &held].concat();
        assert_eq!(String::from_utf8(all).unwrap(), said, "{size} at a time");
        // No more is held than the few bytes that may be the first of a file.
        assert!(held.len() < 12, "{size}: {held:?}");
    }
}

#[test]
fn a_text_with_the_first_line_of_a_pdf_in_it_is_a_text() {
    let said = b"A PDF opens with a line of its own:\n%PDF-1.7\nand has more after it.\n";
    let (text, rest) = told(said, 16);
    let [Piece::Text(held)] = &rest[..] else {
        panic!("{rest:?}");
    };
    assert_eq!([text.as_slice(), held].concat(), said);
}

#[test]
fn a_file_cut_off_is_all_that_is_left_and_nothing_is_held_once_it_stops() {
    let png = picture(ImageFormat::Png, 30, 20);
    let part = &png[..png.len() / 2];
    let file = Piece::File(Kind::Picture(ImageFormat::Png), part.into());
    assert_eq!(told(part, 16), (vec![], vec![file]));
    let mut stream = Stream::default();
    assert!(stream.push(part).is_empty());
    assert_eq!(stream.stop(), part);
    assert_eq!(*stream.push(part), *part, "as any bytes from now on");
    assert_eq!(stream.pieces(), []);
}
