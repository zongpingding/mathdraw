//! Parse source without expanding macros or loading the project's dependencies.
use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    visit::{self, Visit},
    Block, Expr, Signature,
};

#[derive(Default)]
struct Check {
    file: String,
    name: String,
    depth: usize,
    max: usize,
    errors: usize,
}

struct Tolerances<'a> {
    file: &'a str,
    errors: usize,
}

impl Tolerances<'_> {
    fn literal(&mut self, raw: &str, span: Span) {
        let value = raw.replace('_', "").to_ascii_lowercase();
        let Some((base, _)) = value.split_once("e-") else { return };
        if base.parse::<f64>() == Ok(1.) {
            println!("{}:{} move {} to geometry/tolerance.rs", self.file, span.start().line, raw);
            self.errors += 1;
        }
    }

    fn tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(lit) => self.literal(&lit.to_string(), lit.span()),
                _ => {}
            }
        }
    }
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|id| id == "test"))
    })
}

impl<'a> Visit<'a> for Tolerances<'_> {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if !test_only(&m.attrs) {
            visit::visit_item_mod(self, m);
        }
    }

    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_item_fn(self, f);
        }
    }

    fn visit_lit_float(&mut self, lit: &'a syn::LitFloat) {
        self.literal(&lit.to_string(), lit.span());
    }

    fn visit_macro(&mut self, m: &'a syn::Macro) {
        self.tokens(m.tokens.clone());
    }
}

impl Check {
    fn function(&mut self, sig: &Signature, body: &Block) {
        let start = sig.fn_token.span.start().line;
        let lines = body.brace_token.span.close().end().line - start + 1;
        self.name = sig.ident.to_string();
        self.depth = 0;
        self.max = 0;
        self.visit_block(body);
        if self.max > 3 || lines > 100 {
            println!("{}:{} {} {} lines, depth {}", self.file, start, self.name, lines, self.max);
            self.errors += 1;
        }
    }
}

impl<'a> Visit<'a> for Check {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.function(&f.sig, &f.block);
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        self.function(&f.sig, &f.block);
    }
    fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
        if let Some(body) = &f.default {
            self.function(&f.sig, body);
        }
    }

    fn visit_expr(&mut self, e: &'a Expr) {
        let flow = matches!(e, Expr::If(_) | Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) | Expr::Match(_));
        self.depth += usize::from(flow);
        self.max = self.max.max(self.depth);
        if let Expr::If(branch) = e {
            self.visit_expr(&branch.cond);
            self.visit_block(&branch.then_branch);
            self.depth -= 1;
            if let Some((_, tail)) = &branch.else_branch {
                let extra = usize::from(!matches!(**tail, Expr::If(_)));
                self.depth += extra;
                self.visit_expr(tail);
                self.depth -= extra;
            }
            return;
        }
        visit::visit_expr(self, e);
        self.depth -= usize::from(flow);
    }
}

fn main() {
    let mut check = Check::default();
    for file in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&file).unwrap();
        check.file = file;
        let tree = syn::parse_file(&src).unwrap_or_else(|e| panic!("{} {e}", check.file));
        check.visit_file(&tree);
        if check.file.starts_with("crates/")
            && check.file.contains("/src/")
            && check.file != "crates/mathdraw-core/src/geometry/tolerance.rs"
            && !check.file.ends_with("_demo.rs")
        {
            let mut tolerances = Tolerances { file: &check.file, errors: 0 };
            tolerances.visit_file(&tree);
            check.errors += tolerances.errors;
        }
    }
    if check.errors > 0 {
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_inline_tolerances_in_expressions_and_macros() {
        let source = r#"
            fn compute() {
                let _ = 1.0E-9_f64;
                let _ = vec![(1e-6, 0.0)];
                let _ = "1e-6";
            }
            #[cfg(test)]
            mod tests { fn example() { let _ = 1e-9; } }
            #[test] fn inline_test() { assert!(1e-8 > 0.0); }
        "#;
        let mut check = Tolerances { file: "sample.rs", errors: 0 };
        check.visit_file(&syn::parse_file(source).unwrap());
        assert_eq!(check.errors, 2);
    }
}
