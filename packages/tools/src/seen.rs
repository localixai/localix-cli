//! What a model sees of what goes on to it (B13): the pictures and PDFs in a text a program prints,
//! or among the bytes of a command, known by their bytes, taken out with a word left in their place,
//! and given beside the text as large as the model sees them: a few by themselves, many on sheets.

mod kind;
mod picture;
mod sheet;
mod stream;
mod text;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::catalog::{Pdf, Sight};
use contracts::tool::{Image, Media, Seen};

pub(crate) use self::kind::Kind;
pub use self::picture::{MAX_BYTES, picture};
pub(crate) use self::stream::{Piece, Stream};
use self::text::files;

/// The most of them one call gives: a loop that does not end is not a gallery.
const MOST: usize = 64;
/// The kind of a file a model sees, where `text` is one in base64 and nothing else.
pub(crate) fn visible(text: &str) -> Option<Kind> {
    text::file(text).filter(|kind| kind.pictured().is_some() || *kind == Kind::Pdf)
}

/// The largest PDF given as it is: a host reads each page of it as text and as a picture.
const LARGEST_PDF: usize = 8 << 20;

/// What one call gives a model to see, gathered as it comes.
#[derive(Debug, Default)]
pub(crate) struct Eye {
    /// What the model sees; `None` for one that only reads.
    sight: Option<Sight>,
    pictures: Vec<Found>,
    pdfs: Vec<Seen>,
}

/// Which it was of those that came with it: its number, and that in words.
type From = (usize, String);

/// A picture among what a call gave.
#[derive(Debug)]
struct Found {
    /// As its word has it.
    number: usize,
    /// As large as the model sees it.
    image: Image,
    /// Its file, where it is a strip, which is shown in parts.
    strip: Option<Vec<u8>>,
}

impl Eye {
    pub(crate) fn new(sight: Option<Sight>) -> Self {
        Self {
            sight,
            ..Self::default()
        }
    }

    /// `text` with a word in the place of each file in base64 in it; `whence` says of one, by its
    /// base64, which of those that came with it it is.
    pub(crate) fn read(&mut self, text: &str, whence: impl Fn(&str) -> Option<From>) -> String {
        files(text, |file| {
            self.word(file.kind, &file.bytes, whence(file.written))
        })
    }

    /// The word that stands for the file `bytes`, of `kind`: kept to be seen where the model can.
    pub(crate) fn word(&mut self, kind: Kind, bytes: &[u8], from: Option<From>) -> String {
        let (name, size) = (kind.name(), written(bytes.len()));
        let unshown = |why: &str| format!("[{name}, {size}: {why}]");
        let taken = match (kind.pictured(), self.sight) {
            (_, Some(_)) if self.pictures.len() + self.pdfs.len() == MOST => {
                return unshown("not shown, as too many came before it");
            }
            (Some(format), Some(sight)) => picture::fitted(bytes, format, sight),
            (Some(_), None) => return unshown("you see no pictures; a command can read it"),
            (None, _) if kind != Kind::Pdf => return unshown("a command can read it"),
            (None, _) if kind.end(bytes).is_none() => None,
            (None, Some(sight)) if sight.pdf == Pdf::Taken && bytes.len() <= LARGEST_PDF => {
                let name = format!("PDF {}", self.pdfs.len() + 1);
                let word = format!("[{name}, {size}: below]");
                let media = Media::Pdf(STANDARD.encode(bytes));
                self.pdfs.push(Seen { name, media });
                return word;
            }
            (None, _) => return unshown("not shown; a command can read it (`pdftotext`)"),
        };
        let (Some((image, (width, height))), Some(sight)) = (taken, self.sight) else {
            return unshown("broken, or cut off: only a whole one can be shown");
        };
        // The number it came with, or the first that no other has.
        let (came, said) = from.map_or((0..0, String::new()), |(at, said)| {
            (at..at + 1, format!(", {said}"))
        });
        let taken = |number: &usize| self.pictures.iter().any(|it| it.number == *number);
        let number = came.chain(1..).find(|number| !taken(number)).unwrap_or(0);
        let strip = picture::strip((width, height), sight).then(|| bytes.to_vec());
        self.pictures.push(Found {
            number,
            image,
            strip,
        });
        format!("[picture {number}, {width}x{height}{said}: below]")
    }

    /// All of it as the model is given it, under the names its words have.
    pub(crate) fn seen(self) -> Vec<Seen> {
        let sheets = |sight| sheet::sheets(&self.pictures, sight);
        let mut seen = self.sight.map_or_else(Vec::new, sheets);
        seen.extend(self.pdfs);
        seen
    }
}

/// The person's own picture, `name`, as a model with `sight` is given it: as large as it sees, a strip in
/// parts. A model of which nothing says that it sees is given it as it came, for its host to judge.
#[must_use]
pub fn attached(name: &str, image: Image, sight: Option<Sight>) -> Vec<(String, Image)> {
    let mut eye = Eye::new(sight);
    let file = STANDARD.decode(&image.data).unwrap_or_default();
    if let Some(kind) = Kind::of(&file) {
        eye.word(kind, &file, None);
    }
    let own = |it: Seen| match it.media {
        Media::Picture(image) => Some((it.name.replacen("Picture 1", name, 1), image)),
        Media::Pdf(_) => None,
    };
    let given: Vec<_> = eye.seen().into_iter().filter_map(own).collect();
    if given.is_empty() {
        return vec![(name.to_owned(), image)];
    }
    given
}

/// A size as a person says it.
fn written(bytes: usize) -> String {
    match bytes >> 20 {
        0 => format!("{} KB", bytes.div_ceil(1 << 10)),
        most => format!("{most} MB"),
    }
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
