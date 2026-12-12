//! Parse source without expanding macros or loading the project's dependencies.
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
    }
    if check.errors > 0 {
        std::process::exit(1)
    }
}
