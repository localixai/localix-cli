//! A crate's working code as the structure rules read it: which of its top modules each file
//! names, how many methods each type has and which lints are set aside. Read from the tokens, so a comment or a string
//! names nothing and a path inside a macro counts as any other.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use quote::ToTokens as _;
use syn::{Attribute, ImplItem, Item, Meta};

/// A name one file takes from another top module of its crate.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Taken {
    /// The top module of the file that names it.
    pub(super) from: String,
    /// The top module named.
    pub(super) to: String,
    /// What is taken of it: the first name after the module; the module itself when none follows.
    pub(super) name: String,
    /// The file, under `src/`.
    pub(super) file: String,
}

/// What the rules read of one crate.
#[derive(Debug, Default)]
pub(super) struct Source {
    pub(super) modules: BTreeSet<String>,
    pub(super) taken: BTreeSet<Taken>,
    /// Methods by the type they are on, `module::Type`, over every `impl` that is no trait's.
    pub(super) methods: BTreeMap<String, usize>,
    /// The lints set aside, each with how many times.
    pub(super) exceptions: BTreeMap<String, usize>,
}

/// One file: its module path under the crate, and its items that are not for tests alone.
pub(super) struct File {
    pub(super) shown: String,
    pub(super) path: Vec<String>,
    pub(super) items: Vec<Item>,
}

/// Reads the crate whose sources are under `src`.
pub(super) fn read(src: &Path) -> Source {
    let mut found = Vec::new();
    under(src, &mut found);
    let texts = (found.into_iter()).map(|path| {
        let text = std::fs::read_to_string(&path).unwrap();
        (path.strip_prefix(src).unwrap().to_path_buf(), text)
    });
    of(texts.collect())
}

/// Every Rust file under `dir`.
fn under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            under(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// A crate of these files, each by its path under `src`.
pub(super) fn of(mut texts: Vec<(PathBuf, String)>) -> Source {
    texts.sort();
    let files = files(texts);
    let modules: BTreeSet<String> = (files.iter())
        .filter_map(|file| file.path.first().cloned())
        .collect();
    let root = super::names::reexported(&files, &modules);
    let mut source = Source {
        modules,
        ..Source::default()
    };
    for file in &files {
        for (lint, count) in super::exceptions::of(&file.items) {
            *source.exceptions.entry(lint).or_default() += count;
        }
        let Some(own) = file.path.first() else {
            continue;
        };
        for (to, name) in super::names::of(file, &source.modules, &root) {
            if to != *own {
                source.taken.insert(Taken {
                    from: own.clone(),
                    to,
                    name,
                    file: file.shown.clone(),
                });
            }
        }
        for item in &file.items {
            if let Some((of, count)) = methods(item) {
                *source.methods.entry(format!("{own}::{of}")).or_default() += count;
            }
        }
    }
    source
}

/// The files of working code: what a `#[cfg(test)]` declares is left out with all that lies under
/// it.
fn files(texts: Vec<(PathBuf, String)>) -> Vec<File> {
    let mut left_out: Vec<PathBuf> = Vec::new();
    let mut files = Vec::new();
    for (path, text) in texts {
        let parsed =
            syn::parse_file(&text).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        let (for_tests, items): (Vec<Item>, Vec<Item>) = (parsed.items.into_iter())
            .partition(|item| attributes(item).iter().any(only_for_tests));
        left_out.extend(for_tests.iter().filter_map(|item| declared(&path, item)));
        files.push((path, items));
    }
    (files.into_iter())
        .filter(|(path, _)| {
            let folder = path.with_extension("");
            !(left_out.iter())
                .any(|test| *path == *test || folder.starts_with(test.with_extension("")))
        })
        .map(|(path, items)| {
            let mut parts: Vec<String> = (path.with_extension("").iter())
                .map(|part| part.to_string_lossy().into_owned())
                .collect();
            if parts.len() == 1 && matches!(parts[0].as_str(), "lib" | "main") {
                parts.clear();
            }
            File {
                shown: path.display().to_string(),
                path: parts,
                items,
            }
        })
        .collect()
}

/// The file a `mod x;` in `file` declares, by its `#[path]` or by its name.
fn declared(file: &Path, item: &Item) -> Option<PathBuf> {
    let Item::Mod(module) = item else {
        return None;
    };
    if module.content.is_some() {
        return None;
    }
    let beside = file.parent()?;
    let named = module.attrs.iter().find_map(|attr| match &attr.meta {
        Meta::NameValue(pair) if pair.path.is_ident("path") => {
            Some(pair.value.to_token_stream().to_string())
        }
        Meta::NameValue(_) | Meta::Path(_) | Meta::List(_) => None,
    });
    if let Some(named) = named {
        return Some(beside.join(named.trim_matches('"')));
    }
    let root = beside == Path::new("") && matches!(file.file_stem()?.to_str()?, "lib" | "main");
    let folder = if root {
        beside.to_path_buf()
    } else {
        file.with_extension("")
    };
    Some(folder.join(format!("{}.rs", module.ident)))
}

/// Whether `attr` is a `cfg` that holds in tests alone.
fn only_for_tests(attr: &Attribute) -> bool {
    let Meta::List(list) = &attr.meta else {
        return false;
    };
    let said = list.tokens.to_string();
    let words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).collect();
    list.path.is_ident("cfg") && words.contains(&"test") && !words.contains(&"not")
}

fn attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::TraitAlias(_) | Item::Verbatim(_) | _ => &[],
    }
}

/// How many methods an `impl` that is no trait's gives its type.
fn methods(item: &Item) -> Option<(String, usize)> {
    let Item::Impl(item) = item else { return None };
    if item.trait_.is_some() {
        return None;
    }
    let syn::Type::Path(of) = item.self_ty.as_ref() else {
        return None;
    };
    let methods = (item.items.iter())
        .filter(|inner| matches!(inner, ImplItem::Fn(_)))
        .count();
    Some((of.path.segments.last()?.ident.to_string(), methods))
}
