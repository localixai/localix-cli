//! What a file is, by its first bytes, and how long one is that stands among others.

use image::ImageFormat;

/// The kinds of file told apart: those a model sees, and those whose bytes are no text to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Picture(ImageFormat),
    Pdf,
    Other(&'static str),
}

/// The first bytes of each kind; `?` stands for any byte (a file's length, which some begin with).
const STARTS: [(&[u8], Kind); 15] = [
    (b"\x89PNG\r\n\x1a\n", Kind::Picture(ImageFormat::Png)),
    (b"\xff\xd8\xff", Kind::Picture(ImageFormat::Jpeg)),
    (b"GIF87a", Kind::Picture(ImageFormat::Gif)),
    (b"GIF89a", Kind::Picture(ImageFormat::Gif)),
    (b"RIFF????WEBP", Kind::Picture(ImageFormat::WebP)),
    (b"%PDF-1.", Kind::Pdf),
    (b"%PDF-2.", Kind::Pdf),
    (b"RIFF????WAVE", Kind::Other("a sound (WAV)")),
    (b"ID3", Kind::Other("a sound (MP3)")),
    (b"OggS", Kind::Other("a sound (Ogg)")),
    (b"fLaC", Kind::Other("a sound (FLAC)")),
    (b"????ftyp", Kind::Other("a video or a sound (MP4)")),
    (b"\x1a\x45\xdf\xa3", Kind::Other("a video (WebM)")),
    (b"PK\x03\x04", Kind::Other("a ZIP or an office file")),
    (b"\x1f\x8b\x08", Kind::Other("a gzip file")),
];

/// Whether `bytes` go as `start` does, as far as both do.
fn agree(start: &[u8], bytes: &[u8]) -> bool {
    (start.iter().zip(bytes)).all(|(want, byte)| *want == b'?' || want == byte)
}

impl Kind {
    /// What `bytes` begin as.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        let begins = |start: &[u8]| bytes.len() >= start.len() && agree(start, bytes);
        (STARTS.iter().find(|(start, _)| begins(start))).map(|(_, kind)| *kind)
    }

    /// Whether `bytes` begin a file a model sees, or may, when there are too few to tell.
    pub(super) fn opens(bytes: &[u8]) -> bool {
        // The high bytes of a GIF's two sides, which a text that names it has as letters.
        let words = [7, 9].iter().any(|at| bytes.get(*at) >= Some(&b' '));
        STARTS.iter().any(|(start, kind)| match kind {
            Self::Picture(ImageFormat::Gif) => agree(start, bytes) && !words,
            Self::Picture(_) | Self::Pdf => agree(start, bytes),
            Self::Other(_) => false,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Picture(ImageFormat::Jpeg) => "a JPEG picture",
            Self::Picture(ImageFormat::Gif) => "a GIF picture",
            Self::Picture(ImageFormat::WebP) => "a WebP picture",
            Self::Picture(_) => "a PNG picture",
            Self::Pdf => "a PDF",
            Self::Other(name) => name,
        }
    }

    pub(crate) const fn pictured(self) -> Option<ImageFormat> {
        match self {
            Self::Picture(format) => Some(format),
            Self::Pdf | Self::Other(_) => None,
        }
    }

    /// Where the file of this kind that `bytes` begin with ends, if its end is there.
    pub(super) fn end(self, bytes: &[u8]) -> Option<usize> {
        match self {
            Self::Picture(ImageFormat::Png) => png(bytes),
            Self::Picture(ImageFormat::Jpeg) => jpeg(bytes),
            Self::Picture(ImageFormat::Gif) => last(bytes, b"GIF8", b"\0;"),
            Self::Picture(_) => {
                let size = usize::try_from(number(bytes, 4, u32::from_le_bytes)?).ok()?;
                (size.checked_add(8)?)
                    .checked_next_multiple_of(2)
                    .filter(|end| *end <= bytes.len())
            }
            Self::Pdf => last(bytes, b"%PDF-", b"%%EOF"),
            Self::Other(_) => None,
        }
    }
}

/// The number of four bytes at `at`, as `read` reads one.
fn number(bytes: &[u8], at: usize, read: fn([u8; 4]) -> u32) -> Option<u32> {
    Some(read(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// Past the chunk that ends it: each has its length, its name, its data and a sum of them.
fn png(bytes: &[u8]) -> Option<usize> {
    let mut at = 8;
    loop {
        let length = usize::try_from(number(bytes, at, u32::from_be_bytes)?).ok()?;
        let last = bytes.get(at + 4..at + 8)? == b"IEND";
        at = at.checked_add(length)?.checked_add(12)?;
        if last {
            return (at <= bytes.len()).then_some(at);
        }
    }
}

/// Past the marker that ends it: each segment has its length, and the data after a scan's has no
/// marker in it but those that let a reader find its place again.
fn jpeg(bytes: &[u8]) -> Option<usize> {
    let mut at = 2;
    loop {
        at += bytes.get(at..)?.windows(2).position(|two| {
            two.first() == Some(&0xff) && !matches!(two.last(), Some(0 | 0xff | 0xd0..=0xd7))
        })?;
        let marker = *bytes.get(at + 1)?;
        at += 2;
        if marker == 0xd9 {
            return Some(at);
        }
        let length: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
        at += usize::from(u16::from_be_bytes(length));
    }
}

/// Past the last `end` (a PDF has one more for each change saved to it, a GIF one by chance among
/// its colours) before another file begins with `start`.
fn last(bytes: &[u8], start: &[u8], end: &[u8]) -> Option<usize> {
    let more = bytes.get(start.len()..)?;
    let next = more.windows(start.len()).position(|it| it == start);
    let own = bytes.get(..next.map_or(bytes.len(), |at| at + start.len()))?;
    let at = own.windows(end.len()).rposition(|it| it == end)?;
    Some(at + end.len())
}

#[cfg(test)]
#[path = "kind_tests.rs"]
mod tests;
