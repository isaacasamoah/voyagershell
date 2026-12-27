use anyhow::{Context, Result};
use proc_macro2::{TokenStream, TokenTree};
use std::collections::BTreeSet;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, ItemFn, ItemMod, Macro, Meta, Token};

#[derive(Debug, Default)]
pub struct Tests {
    pub named: BTreeSet<String>,
    pub ignored: BTreeSet<String>,
    pub in_macros: usize,
}

struct Reader {
    module: Vec<String>,
    tests: Tests,
}

fn applies(meta: &Meta, name: &str) -> bool {
    if meta.path().is_ident("cfg_attr") {
        return meta.require_list().is_ok_and(|list| {
            list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|inner| inner.iter().skip(1).any(|meta| applies(meta, name)))
        });
    }
    meta.path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == name)
}

fn any(attributes: &[Attribute], name: &str) -> bool {
    attributes
        .iter()
        .any(|attribute| applies(&attribute.meta, name))
}

fn in_tokens(tokens: TokenStream) -> usize {
    let mut found = 0;
    let mut after_hash = false;
    for token in tokens {
        let hash = matches!(&token, TokenTree::Punct(punct) if punct.as_char() == '#');
        if let TokenTree::Group(group) = token {
            let is_test = after_hash
                && syn::parse2::<Meta>(group.stream()).is_ok_and(|meta| applies(&meta, "test"));
            found += if is_test {
                1
            } else {
                in_tokens(group.stream())
            };
        }
        after_hash = hash;
    }
    found
}

impl<'ast> Visit<'ast> for Reader {
    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        self.module.push(item.ident.to_string());
        visit::visit_item_mod(self, item);
        self.module.pop();
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if any(&item.attrs, "test") {
            let mut path = self.module.clone();
            path.push(item.sig.ident.to_string());
            let path = path.join("::");
            if any(&item.attrs, "ignore") {
                self.tests.ignored.insert(path.clone());
            }
            self.tests.named.insert(path);
        }
        visit::visit_item_fn(self, item);
    }

    fn visit_macro(&mut self, item: &'ast Macro) {
        self.tests.in_macros += in_tokens(item.tokens.clone());
    }
}

pub fn module_of(file: &str) -> Vec<String> {
    let mut module: Vec<String> = file
        .trim_end_matches(".rs")
        .split('/')
        .map(str::to_owned)
        .collect();
    if matches!(module.last().map(String::as_str), Some("mod" | "lib")) {
        module.pop();
    }
    module
}

pub fn tests_in(file: &str, source: &str) -> Result<Tests> {
    let parsed = syn::parse_file(source).with_context(|| format!("could not parse {file}"))?;
    let mut reader = Reader {
        module: module_of(file),
        tests: Tests::default(),
    };
    reader.visit_file(&parsed);
    Ok(reader.tests)
}
