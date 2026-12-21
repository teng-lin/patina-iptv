use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{Expr, Item, Stmt};

#[allow(dead_code)]
#[path = "../../../../../crates/iptv-app/tests/app/architecture/round_two/source.rs"]
mod source;
use source::{Imports, test_only};

type Calls = BTreeMap<(String, String, String, String), usize>;

pub(super) fn scan(src: &Path) -> io::Result<Calls> {
    let mut calls = Calls::new();
    let root = parse(&src.join("root.rs"))?;
    walk(src, "root", &root.items, &mut calls)?;
    Ok(calls)
}

fn parse(path: &Path) -> io::Result<syn::File> {
    syn::parse_file(&std::fs::read_to_string(path)?)
        .map_err(|err| io::Error::other(format!("{}: {err}", path.display())))
}

fn walk(src: &Path, module: &str, items: &[Item], calls: &mut Calls) -> io::Result<()> {
    let mut visitor = Caller {
        module,
        scopes: vec![Imports::from_items(items)],
        calls,
    };
    for item in items {
        if let Item::Mod(child) = item {
            if test_only(&child.attrs) {
                continue;
            }
            let next = format!("{module}::{}", child.ident);
            if let Some((_, nested)) = &child.content {
                walk(src, &next, nested, visitor.calls)?;
            } else {
                let dir = src.join(next.replace("::", "/"));
                let file = dir.with_extension("rs");
                let parsed = parse(&if file.is_file() {
                    file
                } else {
                    dir.join("mod.rs")
                })?;
                walk(src, &next, &parsed.items, visitor.calls)?;
            }
        } else {
            visitor.visit_item(item);
        }
    }
    Ok(())
}

struct Caller<'a> {
    module: &'a str,
    scopes: Vec<Imports>,
    calls: &'a mut Calls,
}

impl Caller<'_> {
    fn record(&mut self, path: &syn::Path) {
        let Some(owner) = self.module.split("::").nth(1) else {
            return;
        };
        let head = path.segments[0].ident.to_string();
        let imports = self
            .scopes
            .iter()
            .rev()
            .find(|scope| scope.contains(&head))
            .unwrap_or(&self.scopes[0]);
        let parts = imports.resolve(path, self.module);
        if let [root, target, symbol @ ..] = parts.as_slice()
            && root == "root"
            && target != owner
            && !symbol.is_empty()
        {
            *self
                .calls
                .entry((
                    owner.into(),
                    target.clone(),
                    self.module.into(),
                    symbol.join("::"),
                ))
                .or_default() += 1;
        }
    }
}

impl<'ast> Visit<'ast> for Caller<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_item_fn(self, f);
        }
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        if !test_only(&i.attrs) {
            visit::visit_item_impl(self, i);
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_impl_item_fn(self, f);
        }
    }
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let items = block.stmts.iter().filter_map(|stmt| match stmt {
            Stmt::Item(i) => Some(i),
            _ => None,
        });
        self.scopes.push(Imports::from_items(items));
        visit::visit_block(self, block);
        self.scopes.pop();
    }
    // matches! often contains a real player-state read in its first argument.
    // Do not count a pattern constructor as a call.
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("matches") {
            let subject = mac.parse_body_with(|input: syn::parse::ParseStream| {
                let value = input.parse::<Expr>()?;
                input.parse::<syn::Token![,]>()?;
                syn::Pat::parse_multi_with_leading_vert(input)?;
                if input.parse::<Option<syn::Token![if]>>()?.is_some() {
                    input.parse::<Expr>()?;
                }
                input.parse::<Option<syn::Token![,]>>()?;
                Ok(value)
            });
            if let Ok(expr) = subject {
                Caller {
                    module: self.module,
                    scopes: self.scopes.clone(),
                    calls: self.calls,
                }
                .visit_expr(&expr);
            }
        }
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*call.func
            && p.qself.is_none()
        {
            self.record(&p.path);
        }
        visit::visit_expr_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_relative_paths_and_test_exclusions() {
        let file = syn::parse_file(
            r#"
            use crate::root::player::play as run;
            fn f() {
                matches!(run(), Some(_));
                { use crate::root::menu as other; other::open(); }
                super::guide::show();
                crate::root::sports::local();
            }
            #[cfg(test)] fn fake() { run(); }
            #[cfg(test)] mod external_tests;
            mod inner { fn g() { super::super::guide::show(); } }
        "#,
        )
        .unwrap();
        let mut calls = Calls::new();
        walk(Path::new("."), "root::sports", &file.items, &mut calls).unwrap();
        let targets: Vec<_> = calls
            .iter()
            .map(|((_, owner, _, _), n)| (owner.as_str(), *n))
            .collect();
        assert_eq!(
            targets,
            [("guide", 1), ("guide", 1), ("menu", 1), ("player", 1)]
        );
    }
}
