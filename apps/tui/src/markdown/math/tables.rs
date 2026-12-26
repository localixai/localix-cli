//! What a formula's commands and scripts are written as: the symbols, the names written upright,
//! the marks, the small letters of scripts, and the letters a mark composes with.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Pairs of a command's name and what it is written as.
const NAMED: &str = include_str!("named.txt");

/// What a command's name is, where this knows it.
#[derive(Clone, Copy)]
pub(super) enum Named {
    /// A symbol, written as it.
    Symbol(&'static str),
    /// A name written upright, as itself.
    Function,
    /// A mark over or under its argument's letters.
    Accent(char),
    /// How its argument looks, not what it says: the argument alone.
    Transparent,
    /// Size or placement: nothing.
    Dropped,
}

/// Every command known by name, built once: a formula looks one up for each of its commands,
/// and a reply may hold tens of thousands.
static NAMES: LazyLock<HashMap<&'static str, Named>> = LazyLock::new(|| {
    let mut table = HashMap::new();
    // From the last to win to the first, as a name in two lists is what the first says.
    for name in DROPPED.split_whitespace() {
        table.insert(name, Named::Dropped);
    }
    for name in TRANSPARENT.split_whitespace() {
        table.insert(name, Named::Transparent);
    }
    let mut accents = ACCENTS.split_whitespace();
    while let (Some(name), Some(mark)) = (accents.next(), accents.next().and_then(coded)) {
        table.insert(name, Named::Accent(mark));
    }
    for name in FUNCTIONS.split_whitespace() {
        table.insert(name, Named::Function);
    }
    let mut words = NAMED.split_whitespace();
    while let (Some(name), Some(symbol)) = (words.next(), words.next()) {
        table.insert(name, Named::Symbol(symbol));
    }
    table
});

/// The character of a code in hexadecimal.
fn coded(code: &str) -> Option<char> {
    char::from_u32(u32::from_str_radix(code, 16).ok()?)
}

/// Names that are written upright, as themselves.
const FUNCTIONS: &str = "sin cos tan cot sec csc arcsin arccos arctan sinh cosh tanh log ln lg exp
lim limsup liminf max min sup inf det dim ker gcd deg arg Pr hom mod bmod";

/// Commands that change how their argument looks and not what it says.
const TRANSPARENT: &str = "text textrm textit textbf textsf texttt mathrm mathit mathbf mathsf
mathtt mathcal mathfrak mathscr boldsymbol bm mbox operatorname boxed underbrace overbrace
substack";

/// Commands about size and placement, which a terminal has one of.
const DROPPED: &str = "left right big Big bigg Bigg bigl bigr Bigl Bigr biggl biggr middle
displaystyle textstyle scriptstyle limits nolimits nonumber notag";

/// Pairs of a mark over or under a letter and the code of the combining character that draws it.
const ACCENTS: &str = "bar 304 overline 305 hat 302 widehat 302 tilde 303 widetilde 303 vec 20d7
overrightarrow 20d7 dot 307 ddot 308 underline 332";

/// Pairs of a character and its small form.
const SUPER: &str = "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺-⁻−⁻=⁼(⁽)⁾aᵃbᵇcᶜdᵈeᵉfᶠgᵍhʰiⁱjʲkᵏlˡmᵐnⁿoᵒpᵖrʳsˢtᵗuᵘvᵛ\
wʷxˣyʸzᶻAᴬBᴮDᴰEᴱGᴳHᴴIᴵJᴶKᴷLᴸMᴹNᴺOᴼPᴾRᴿTᵀUᵁVⱽWᵂ∘°′′";
const SUB: &str = "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊-₋−₋=₌(₍)₎aₐeₑhₕiᵢjⱼkₖlₗmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓβᵦγᵧρᵨφᵩχᵪ";

/// The sets of numbers, the letters `\mathbb` is asked for that every font has.
const DOUBLE: &str = "CℂHℍNℕPℙQℚRℝZℤ";

/// On each line a mark, by its code, and pairs of a character and what it is with the mark, as one
/// character: the compositions of Unicode's NFC for the marks a formula writes. A letter missing here
/// keeps its mark combining, as NFC keeps one it has no character for.
const COMPOSED: &str = include_str!("composed.txt");

pub(super) fn named(name: &str) -> Option<Named> {
    NAMES.get(name).copied()
}

/// `ch` in the pairs of `pairs`: its other half.
fn paired(pairs: &str, ch: char) -> Option<char> {
    let mut chars = pairs.chars();
    while let (Some(from), Some(to)) = (chars.next(), chars.next()) {
        if from == ch {
            return Some(to);
        }
    }
    None
}

pub(super) fn superscript(ch: char) -> Option<char> {
    paired(SUPER, ch)
}

pub(super) fn subscript(ch: char) -> Option<char> {
    paired(SUB, ch)
}

pub(super) fn double(ch: char) -> char {
    paired(DOUBLE, ch).unwrap_or(ch)
}

/// `base` with `mark` as one character, where Unicode has one.
pub(super) fn composed(base: char, mark: char) -> Option<char> {
    let mut marks = COMPOSED.lines().filter_map(|line| line.split_once(' '));
    let (_, pairs) = marks.find(|(code, _)| coded(code) == Some(mark))?;
    paired(pairs, base)
}

/// A mark drawn over or under the character before it: the combining ranges a formula's marks
/// are in.
pub(super) fn is_mark(ch: char) -> bool {
    matches!(ch, '\u{300}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}')
}
