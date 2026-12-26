use super::*;
use crate::testing::{PDF, picture};

const SEEN: [ImageFormat; 4] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::Gif,
    ImageFormat::WebP,
];

#[test]
fn a_picture_is_known_and_ends_where_its_file_does_whatever_comes_after() {
    for format in SEEN {
        let file = picture(format, 40, 30);
        let kind = Kind::of(&file).unwrap();
        assert_eq!(kind, Kind::Picture(format));
        let more = [file.as_slice(), b"\n--- next\n"].concat();
        assert_eq!(kind.end(&more), Some(file.len()), "{format:?}");
        // Cut off anywhere, it has no end.
        for length in [file.len() - 1, file.len() / 2, 14] {
            assert_eq!(kind.end(&file[..length]), None, "{format:?} {length}");
        }
    }
}

#[test]
fn a_pdf_ends_with_the_last_of_its_ends_before_another_begins() {
    let changed = [PDF, b"2 0 obj\n<<>>\nendobj\n%%EOF"].concat();
    assert_eq!(Kind::of(&changed), Some(Kind::Pdf));
    let two = [changed.as_slice(), b"\n", PDF].concat();
    assert_eq!(Kind::Pdf.end(&two), Some(changed.len()));
    assert_eq!(Kind::Pdf.end(b"%PDF-1.4\nno end"), None);
}

#[test]
fn what_a_model_does_not_see_is_named_and_a_text_is_nothing() {
    let named = |bytes: &[u8]| Kind::of(bytes).map(Kind::name);
    assert_eq!(named(b"RIFF\0\0\0\0WAVEfmt "), Some("a sound (WAV)"));
    assert_eq!(
        named(b"\0\0\0\x18ftypmp42"),
        Some("a video or a sound (MP4)")
    );
    assert_eq!(named(b"PK\x03\x04rest"), Some("a ZIP or an office file"));
    assert_eq!(named(b"fn main() {}"), None);
    assert_eq!(named(b""), None);
}
