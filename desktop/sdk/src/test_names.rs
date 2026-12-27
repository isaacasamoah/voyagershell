use anyhow::{Context, Result};
use std::collections::BTreeSet;
use syn::visit::{self, Visit};
use syn::{Attribute, ItemFn, ItemMod};

#[derive(Default)]
pub struct Tests {
    module: Vec<String>,
    pub named: BTreeSet<String>,
    pub ignored: BTreeSet<String>,
}

fn any(attributes: &[Attribute], name: &str) -> bool {
    attributes.iter().any(|attribute| {
        let last = attribute.path().segments.last();
        last.is_some_and(|segment| segment.ident == name)
    })
}

impl<'ast> Visit<'ast> for Tests {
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
                self.ignored.insert(path.clone());
            }
            self.named.insert(path);
        }
    }
}

pub fn tests_in(file: &str, source: &str) -> Result<Tests> {
    let parsed = syn::parse_file(source).with_context(|| format!("could not parse {file}"))?;
    let module = file.trim_end_matches("lib.rs").trim_end_matches("mod.rs");
    let mut tests = Tests {
        module: module
            .trim_end_matches(".rs")
            .split('/')
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect(),
        ..Tests::default()
    };
    tests.visit_file(&parsed);
    Ok(tests)
}
