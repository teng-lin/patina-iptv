//! Keep league selection in catalog data instead of shared matching branches.

use std::collections::BTreeSet;
use std::path::Path;
use syn::buffer::{Cursor, TokenBuffer};
use syn::parse::Parser as _;
use syn::visit::{self, Visit};
use syn::{
    BinOp, Expr, ExprBinary, ExprCall, ExprMethodCall, Ident, ItemConst, ItemFn, ItemMod, Macro,
    Pat, Token,
};

use super::files::{app_sources_at, file_name, sources};
use super::round_two::source::test_only;

#[test]
fn shipped_sports_matching_uses_league_metadata() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let keys = iptv_core::sports::leagues::LEAGUES
        .iter()
        .map(|league| league.key)
        .collect();
    let mut violations = Vec::new();
    for subtree in [
        "crates/iptv-runtime/src/sports",
        "crates/iptv-core/src/sports",
    ] {
        let mut files = Vec::new();
        sources(&root.join(subtree), &mut files);
        files.sort_unstable();
        for path in files {
            let name = path.file_name().unwrap().to_str().unwrap();
            let relative = file_name(&root, &path);
            if name == "leagues.rs"
                || name == "tests.rs"
                || name.ends_with("_tests.rs")
                || relative.contains("/tests/")
            {
                continue;
            }
            let source = std::fs::read_to_string(path).unwrap();
            let syntax =
                syn::parse_file(&source).unwrap_or_else(|error| panic!("{relative}: {error}"));
            let mut check = LeagueLiterals {
                keys: &keys,
                hits: BTreeSet::new(),
            };
            check.visit_file(&syntax);
            violations.extend(
                check
                    .hits
                    .into_iter()
                    .map(|hit| format!("{relative} {hit}")),
            );
        }
    }
    assert!(
        violations.is_empty(),
        "use league metadata for shared Sports matching:\n{}",
        violations.join("\n")
    );
}

struct LeagueLiterals<'a> {
    keys: &'a BTreeSet<&'static str>,
    hits: BTreeSet<String>,
}

fn called_name(function: &Expr) -> Option<&Ident> {
    let Expr::Path(path) = function else {
        return None;
    };
    path.path.segments.last().map(|segment| &segment.ident)
}

fn is_comparison(name: &Ident) -> bool {
    matches!(
        name.to_string().as_str(),
        "eq" | "ne" | "eq_ignore_ascii_case" | "contains"
    )
}

impl LeagueLiterals<'_> {
    fn literal(&mut self, literal: &syn::Lit, context: &str) {
        if let syn::Lit::Str(value) = literal
            && self.keys.contains(value.value().as_str())
        {
            self.hits.insert(format!("{context}: {}", value.value()));
        }
    }

    fn operand(&mut self, expr: &Expr, context: &str) {
        match expr {
            Expr::Lit(literal) => self.literal(&literal.lit, context),
            Expr::Reference(reference) => self.operand(&reference.expr, context),
            Expr::Paren(paren) => self.operand(&paren.expr, context),
            Expr::Array(array) => {
                for elem in &array.elems {
                    self.operand(elem, context);
                }
            }
            Expr::Call(call)
                if called_name(&call.func).is_some_and(|name| {
                    matches!(name.to_string().as_str(), "Some" | "LeagueKey" | "from")
                }) =>
            {
                for argument in &call.args {
                    self.operand(argument, context);
                }
            }
            Expr::MethodCall(call)
                if call.args.is_empty()
                    && matches!(
                        call.method.to_string().as_str(),
                        "into" | "to_owned" | "to_string" | "as_str"
                    ) =>
            {
                self.operand(&call.receiver, context)
            }
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for LeagueLiterals<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if !test_only(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &'ast ItemFn) {
        if !test_only(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_item_const(&mut self, constant: &'ast ItemConst) {
        if !test_only(&constant.attrs) {
            self.operand(&constant.expr, "league key constant");
            visit::visit_item_const(self, constant);
        }
    }

    fn visit_expr_binary(&mut self, binary: &'ast ExprBinary) {
        if matches!(binary.op, BinOp::Eq(_) | BinOp::Ne(_)) {
            self.operand(&binary.left, "comparison");
            self.operand(&binary.right, "comparison");
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if is_comparison(&call.method) {
            self.operand(&call.receiver, "comparison method");
            for argument in &call.args {
                self.operand(argument, "comparison method");
            }
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if called_name(&call.func).is_some_and(is_comparison) {
            for argument in &call.args {
                self.operand(argument, "comparison function");
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_pat(&mut self, pattern: &'ast Pat) {
        if let Pat::Lit(literal) = pattern {
            self.literal(&literal.lit, "match pattern");
        }
        visit::visit_pat(self, pattern);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if node
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "matches")
        {
            let parse = |input: syn::parse::ParseStream<'_>| {
                let expr = input.parse::<Expr>()?;
                input.parse::<Token![,]>()?;
                let pattern = Pat::parse_multi_with_leading_vert(input)?;
                let guard = input
                    .peek(Token![if])
                    .then(|| {
                        input.parse::<Token![if]>()?;
                        input.parse::<Expr>()
                    })
                    .transpose()?;
                let _ = input.parse::<Option<Token![,]>>()?;
                Ok((expr, pattern, guard))
            };
            let (expr, pattern, guard) = parse.parse2(node.tokens.clone()).expect("parse matches!");
            self.visit_expr(&expr);
            self.visit_pat(&pattern);
            if let Some(guard) = guard.as_ref() {
                self.visit_expr(guard);
            }
        }
    }
}

#[test]
fn league_literal_scanner_recognizes_wrappers_and_skips_tests_and_lookups() {
    let file = syn::parse_file(
        r#"
        fn matching(event: Event, key: &str, hint: Option<&str>) {
            let _ = league("premier-league");
            let _ = event.league == LeagueKey("nba".into());
            let _ = hint == Some("nfl");
            let _ = key.eq(&"mlb".to_owned());
            let _ = PartialEq::eq(&event.league, &LeagueKey(String::from("nhl")));
            let _ = matches!(hint, Some("ncaab" | "ncaawb"));
        }
        #[cfg(test)]
        mod tests {
            fn fixture(key: &str) { let _ = key == "premier-league"; }
        }
        "#,
    )
    .unwrap();
    let keys = [
        "nba",
        "nfl",
        "mlb",
        "nhl",
        "premier-league",
        "ncaab",
        "ncaawb",
    ]
    .into();
    let mut check = LeagueLiterals {
        keys: &keys,
        hits: BTreeSet::new(),
    };
    check.visit_file(&file);
    assert_eq!(
        check.hits,
        [
            "comparison: nba",
            "comparison: nfl",
            "comparison method: mlb",
            "comparison function: nhl",
            "match pattern: ncaab",
            "match pattern: ncaawb",
        ]
        .map(str::to_owned)
        .into()
    );
}

#[test]
fn shipped_app_uses_league_metadata() {
    let (root, paths) = app_sources_at(Path::new(env!("CARGO_MANIFEST_DIR")));
    let keys = iptv_core::sports::leagues::LEAGUES
        .iter()
        .map(|league| league.key)
        .collect();
    let fixture = syn::parse_file(
        r#"
        const _: () = { outer!(nested!("nfl")); };
        #[cfg(test)] fn fixture() { ignored!("nba"); }
    "#,
    )
    .unwrap();
    let mut fixture_check = AppLeagueLiterals {
        keys: &keys,
        hits: BTreeSet::new(),
    };
    fixture_check.visit_file(&fixture);
    assert_eq!(fixture_check.hits, BTreeSet::from(["nfl".to_owned()]));

    let mut violations = Vec::new();
    for path in paths {
        let relative = file_name(&root, &path);
        if relative.ends_with("/tests.rs") || relative.ends_with("_tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        let syntax = syn::parse_file(&source).unwrap_or_else(|error| panic!("{relative}: {error}"));
        let mut check = AppLeagueLiterals {
            keys: &keys,
            hits: BTreeSet::new(),
        };
        check.visit_file(&syntax);
        violations.extend(
            check
                .hits
                .into_iter()
                .map(|key| format!("{relative}: {key}")),
        );
    }
    assert!(
        violations.is_empty(),
        "use league metadata in the app:\n{}",
        violations.join("\n")
    );
}

struct AppLeagueLiterals<'a> {
    keys: &'a BTreeSet<&'static str>,
    hits: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for AppLeagueLiterals<'_> {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !test_only(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if !test_only(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        let value = literal.value();
        if self.keys.contains(value.as_str()) {
            self.hits.insert(value);
        }
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let tokens = TokenBuffer::new2(node.tokens.clone());
        self.visit_tokens(tokens.begin());
    }
}

impl AppLeagueLiterals<'_> {
    fn visit_tokens(&mut self, mut cursor: Cursor<'_>) {
        while let Some((_, next)) = cursor.token_tree() {
            if let Some((group, _, _, _)) = cursor.any_group() {
                self.visit_tokens(group);
            } else if let Some((literal, _)) = cursor.literal()
                && let Ok(string) = syn::parse_str::<syn::LitStr>(&literal.to_string())
            {
                self.visit_lit_str(&string);
            }
            cursor = next;
        }
    }
}
