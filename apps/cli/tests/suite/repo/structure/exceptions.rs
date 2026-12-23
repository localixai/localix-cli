//! The lints set aside in a crate's working code, counted (LS-GATE-5): an `allow` or an `expect`
//! is where a rule does not hold, so their number falls and never grows unseen.

use std::collections::BTreeMap;

use proc_macro2::{Delimiter, TokenTree};
use quote::ToTokens as _;
use syn::Item;

/// The lints `items` set aside, each with how many times.
pub(super) fn of(items: &[Item]) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    for item in items {
        count(&super::names::trees(item.to_token_stream()), &mut found);
    }
    found
}

/// Counts in every attribute of `code`, those a `cfg_attr` gives too.
fn count(code: &[TokenTree], found: &mut BTreeMap<String, usize>) {
    for (at, tree) in code.iter().enumerate() {
        let TokenTree::Group(group) = tree else {
            continue;
        };
        let inner = super::names::trees(group.stream());
        let attribute = group.delimiter() == Delimiter::Bracket
            && matches!(at.checked_sub(1).map(|before| &code[before]),
                Some(TokenTree::Punct(punct)) if matches!(punct.as_char(), '#' | '!'));
        if attribute {
            set_aside(&inner, found);
        } else {
            count(&inner, found);
        }
    }
}

/// The lints an attribute names in its `allow(…)` or `expect(…)`.
fn set_aside(attribute: &[TokenTree], found: &mut BTreeMap<String, usize>) {
    for pair in attribute.windows(2) {
        let [TokenTree::Ident(word), TokenTree::Group(group)] = pair else {
            continue;
        };
        let inner = super::names::trees(group.stream());
        if word == "allow" || word == "expect" {
            for lint in inner.split(is_comma) {
                let lint: String = lint.iter().map(ToString::to_string).collect();
                if !lint.is_empty() && !lint.starts_with("reason=") {
                    *found.entry(lint).or_default() += 1;
                }
            }
        } else if word == "cfg_attr" {
            set_aside(&inner, found);
        }
    }
}

fn is_comma(tree: &TokenTree) -> bool {
    matches!(tree, TokenTree::Punct(punct) if punct.as_char() == ',')
}
