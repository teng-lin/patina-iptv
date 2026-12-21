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
        scopes: vec![Scope::new(Imports::from_items(items))],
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

#[derive(Clone)]
struct Scope {
    imports: Imports,
    values: Vec<String>,
}

impl Scope {
    fn new(imports: Imports) -> Self {
        Self {
            imports,
            values: vec![],
        }
    }
}

// Collect destructured value bindings without treating pattern paths as locals.
impl<'ast> Visit<'ast> for Scope {
    fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
        self.values.push(pat.ident.to_string());
        visit::visit_pat_ident(self, pat);
    }
}

// syn keeps outer attributes on each variant, including expression statements.
macro_rules! test_node {
    ($value:expr, $kind:ident, $($variant:ident),+) => {
        match $value {
            $($kind::$variant(node) => test_only(&node.attrs),)+
            _ => false,
        }
    };
}

struct Caller<'a> {
    module: &'a str,
    scopes: Vec<Scope>,
    calls: &'a mut Calls,
}

impl Caller<'_> {
    fn with_bindings<'a>(
        &mut self,
        patterns: impl IntoIterator<Item = &'a syn::Pat>,
        body: impl FnOnce(&mut Self),
    ) {
        let mut scope = Scope::new(Imports::from_items([]));
        for pat in patterns {
            scope.visit_pat(pat);
        }
        self.scopes.push(scope);
        body(self);
        self.scopes.pop();
    }

    fn record(&mut self, path: &syn::Path) {
        let Some(owner) = self.module.split("::").nth(1) else {
            return;
        };
        let head = path.segments[0].ident.to_string();
        let mut imports = &self.scopes[0].imports;
        for scope in self.scopes.iter().rev() {
            if path.segments.len() == 1 && scope.values.contains(&head) {
                return;
            }
            if scope.imports.contains(&head) {
                imports = &scope.imports;
                break;
            }
        }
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

fn parameters(sig: &syn::Signature) -> impl Iterator<Item = &syn::Pat> {
    sig.inputs.iter().filter_map(|arg| match arg {
        syn::FnArg::Typed(arg) => Some(arg.pat.as_ref()),
        syn::FnArg::Receiver(_) => None,
    })
}

impl<'ast> Visit<'ast> for Caller<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if !test_node!(
            item, Item, Const, Enum, Fn, Impl, Macro, Mod, Static, Struct, Trait, Type, Union
        ) {
            visit::visit_item(self, item);
        }
    }
    fn visit_impl_item(&mut self, item: &'ast syn::ImplItem) {
        use syn::ImplItem;
        if !test_node!(item, ImplItem, Const, Fn, Macro, Type) {
            visit::visit_impl_item(self, item);
        }
    }
    fn visit_trait_item(&mut self, item: &'ast syn::TraitItem) {
        use syn::TraitItem;
        if !test_node!(item, TraitItem, Const, Fn, Macro, Type) {
            visit::visit_trait_item(self, item);
        }
    }
    fn visit_expr(&mut self, expr: &'ast Expr) {
        if !test_node!(
            expr, Expr, Array, Assign, Async, Await, Binary, Block, Break, Call, Cast, Closure,
            Const, Continue, Field, ForLoop, Group, If, Index, Infer, Let, Lit, Loop, Macro, Match,
            MethodCall, Paren, Path, Range, RawAddr, Reference, Repeat, Return, Struct, Try,
            TryBlock, Tuple, Unary, Unsafe, While, Yield
        ) {
            visit::visit_expr(self, expr);
        }
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.with_bindings(parameters(&f.sig), |v| visit::visit_item_fn(v, f));
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.with_bindings(parameters(&f.sig), |v| visit::visit_impl_item_fn(v, f));
    }
    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        self.with_bindings(parameters(&f.sig), |v| visit::visit_trait_item_fn(v, f));
    }
    fn visit_expr_let(&mut self, e: &'ast syn::ExprLet) {
        self.visit_expr(&e.expr);
        self.scopes.last_mut().unwrap().visit_pat(&e.pat);
    }
    fn visit_expr_if(&mut self, e: &'ast syn::ExprIf) {
        // Let-chain bindings cover later conditions and the then branch only.
        self.with_bindings([], |v| {
            v.visit_expr(&e.cond);
            v.visit_block(&e.then_branch);
        });
        if let Some((_, branch)) = &e.else_branch {
            self.visit_expr(branch);
        }
    }
    fn visit_expr_while(&mut self, e: &'ast syn::ExprWhile) {
        self.with_bindings([], |v| visit::visit_expr_while(v, e));
    }
    fn visit_expr_closure(&mut self, c: &'ast syn::ExprClosure) {
        self.with_bindings(&c.inputs, |v| v.visit_expr(&c.body));
    }
    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        if !test_only(&arm.attrs) {
            self.with_bindings([&arm.pat], |v| visit::visit_arm(v, arm));
        }
    }
    fn visit_expr_for_loop(&mut self, e: &'ast syn::ExprForLoop) {
        self.visit_expr(&e.expr);
        self.with_bindings([e.pat.as_ref()], |v| v.visit_block(&e.body));
    }
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let items = block.stmts.iter().filter_map(|stmt| match stmt {
            Stmt::Item(i) => Some(i),
            _ => None,
        });
        self.scopes.push(Scope::new(Imports::from_items(items)));
        for stmt in &block.stmts {
            match stmt {
                Stmt::Local(local) if !test_only(&local.attrs) => {
                    // Initializers and let-else still see the previous binding.
                    self.visit_local(local);
                    self.scopes.last_mut().unwrap().visit_pat(&local.pat);
                }
                Stmt::Local(_) => (),
                Stmt::Macro(m) if test_only(&m.attrs) => (),
                _ => self.visit_stmt(stmt),
            }
        }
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

    fn count_calls(code: &str) -> usize {
        let file = syn::parse_file(code).unwrap();
        let mut calls = Calls::new();
        walk(Path::new("."), "root::sports", &file.items, &mut calls).unwrap();
        calls.values().sum()
    }

    #[test]
    fn local_values_shadow_imports_only_after_binding() {
        assert_eq!(
            count_calls(
                r#"
            use crate::root::player::play as run;
            fn f() {
                { let run = run(); run(); }
                run();
                if let Some(run) = next() && run() { run(); }
                while let Some(run) = next() { run(); }
                let callback = |run: fn()| run();
                match value { Some(run) => run(), None => run() }
                let run = || {};
                run();
                { use crate::root::player::play as run; run(); }
            }
            fn g(run: fn()) { run(); }
        "#
            ),
            4
        );
    }

    #[test]
    fn ignores_test_only_statements_and_items() {
        assert_eq!(
            count_calls(
                r#"
            use crate::root::player::play;
            #[cfg(test)] const TEST: () = play();
            #[cfg(feature = "test-support")] static FAKE: () = play();
            impl Game { #[cfg(test)] const TEST: () = play(); }
            fn f() {
                #[cfg(test)] let _ = play();
                #[cfg(test)] play();
                #[cfg(test)] { play(); }
                #[cfg(test)] matches!(play(), Some(_));
                play();
            }
        "#
            ),
            1
        );
    }
}
