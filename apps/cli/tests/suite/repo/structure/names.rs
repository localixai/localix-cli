//! The names one file takes of its crate's other top modules, read from its tokens: an import, a
//! path in code or in a macro, by `crate` or by enough `super`s, and a name the root gives again.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens as _;
use syn::Item;

use super::source::File;

/// What the crate's root gives under a name of its own (`pub use world::World`): the name to the
/// module it is of.
pub(super) fn reexported(files: &[File], modules: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut given = BTreeMap::new();
    for file in files.iter().filter(|file| file.path.is_empty()) {
        for item in &file.items {
            let Item::Use(item) = item else { continue };
            for path in expanded(&trees(item.tree.to_token_stream())) {
                if let [module, .., name] = path.as_slice()
                    && modules.contains(module)
                {
                    given.insert(name.clone(), module.clone());
                }
            }
        }
    }
    given
}

/// The top modules `file` names, each with what it takes of it. A module imported whole
/// (`use crate::index`) is read on: what it takes is what follows `index::`.
pub(super) fn of(
    file: &File,
    modules: &BTreeSet<String>,
    root: &BTreeMap<String, String>,
) -> BTreeSet<(String, String)> {
    let code: Vec<TokenTree> = (file.items.iter())
        .flat_map(|item| trees(item.to_token_stream()))
        .collect();
    (absolute(&code, &file.path).iter())
        .flat_map(|path| taken(path, &code, modules, root))
        .collect()
}

/// What one path from the root takes of a module: the name after it, or, imported whole, all that
/// `code` takes through it.
fn taken(
    path: &[String],
    code: &[TokenTree],
    modules: &BTreeSet<String>,
    root: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let Some(first) = path.first() else {
        return Vec::new();
    };
    if !modules.contains(first) {
        let given = root
            .get(first)
            .map(|module| (module.clone(), first.clone()));
        return given.into_iter().collect();
    }
    match path.get(1) {
        Some(name) if name != "self" => vec![(first.clone(), name.clone())],
        Some(_) | None => through(code, first),
    }
}

/// What `code` takes of `module` through its name; the module itself when nothing.
fn through(code: &[TokenTree], module: &str) -> Vec<(String, String)> {
    let mut names = after(code, module);
    if names.is_empty() {
        names.insert(module.to_owned());
    }
    (names.into_iter())
        .map(|name| (module.to_owned(), name))
        .collect()
}

/// The first name after each `module::` of `code`.
fn after(code: &[TokenTree], module: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (at, tree) in code.iter().enumerate() {
        match tree {
            TokenTree::Ident(ident) if ident == module && !continues(code, at) => {
                if let Some(TokenTree::Ident(name)) = past_colons(&code[at + 1..]).first() {
                    found.insert(name.to_string());
                }
            }
            TokenTree::Group(group) => found.extend(after(&trees(group.stream()), module)),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
    found
}

/// Whether the name at `at` goes on a path (the `index` of `crate::index`), not starts one: a
/// type after its `:` starts one.
fn continues(code: &[TokenTree], at: usize) -> bool {
    let colon =
        |tree: &TokenTree| matches!(tree, TokenTree::Punct(punct) if punct.as_char() == ':');
    at.checked_sub(2)
        .is_some_and(|before| code[before..at].iter().all(colon))
}

/// Every path of `code` that starts at the crate's root, by `crate` or by enough `super`s of a
/// file whose module path is `own`: the names after the root.
fn absolute(code: &[TokenTree], own: &[String]) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for (at, tree) in code.iter().enumerate() {
        match tree {
            TokenTree::Ident(ident) if ident == "crate" => {
                found.extend(expanded(past_colons(&code[at + 1..])));
            }
            TokenTree::Ident(ident) if ident == "super" && !continues(code, at) => {
                found.extend(risen(&code[at..], own.len()));
            }
            TokenTree::Group(group) => found.extend(absolute(&trees(group.stream()), own)),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
    found
}

/// The paths after the `super`s at the start of `code`, when there are `up` of them: as many as
/// lead to the root.
fn risen(code: &[TokenTree], up: usize) -> Vec<Vec<String>> {
    let is_super =
        |tree: Option<&TokenTree>| matches!(tree, Some(TokenTree::Ident(one)) if one == "super");
    let mut rest = code;
    let mut climbed = 0;
    while is_super(rest.first()) {
        rest = past_colons(&rest[1..]);
        climbed += 1;
    }
    if climbed == up {
        expanded(rest)
    } else {
        Vec::new()
    }
}

/// What follows a `::`; nothing when none is there.
fn past_colons(code: &[TokenTree]) -> &[TokenTree] {
    match code {
        [TokenTree::Punct(one), TokenTree::Punct(two), rest @ ..]
            if one.as_char() == ':' && two.as_char() == ':' =>
        {
            rest
        }
        _ => &[],
    }
}

/// The paths a path or an import tree at the start of `code` stands for: `a::{b, c::D}` is
/// `a::b` and `a::c::D`.
fn expanded(code: &[TokenTree]) -> Vec<Vec<String>> {
    match code.first() {
        Some(TokenTree::Ident(ident)) => {
            let rest = expanded(past_colons(&code[1..]));
            if rest.is_empty() {
                return vec![vec![ident.to_string()]];
            }
            (rest.into_iter())
                .map(|path| std::iter::once(ident.to_string()).chain(path).collect())
                .collect()
        }
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
            trees(group.stream())
                .split(|tree| matches!(tree, TokenTree::Punct(punct) if punct.as_char() == ','))
                .flat_map(expanded)
                .collect()
        }
        Some(TokenTree::Group(_) | TokenTree::Punct(_) | TokenTree::Literal(_)) | None => {
            Vec::new()
        }
    }
}

pub(super) fn trees(stream: TokenStream) -> Vec<TokenTree> {
    stream.into_iter().collect()
}
