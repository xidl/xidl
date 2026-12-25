//! Pure annotation diagnostics over the shared built-in vocabulary.
//!
//! Generation can validate selected contracts without enabling the lint pass. Editors use
//! `BUILTIN_ANNOTATIONS` for completion and `lint` for source diagnostics.

mod arguments;
mod check;
mod walk;

use crate::diagnostic::DiagnosticBag;

pub use crate::annotations::{
    AnnotationDefinition, AnnotationKind, ArgumentShape, BUILTIN_ANNOTATIONS, Site,
};
pub use crate::diagnostic::{Diagnostic, DiagnosticCode, Severity};

/// AST diagnostic pass validating built-in annotation names, placement, and arguments.
#[derive(Debug, Default, Clone, Copy)]
pub struct AnnotationLintPass {
    selected: Option<AnnotationKind>,
}

impl AnnotationLintPass {
    /// Creates a pass checking all built-in annotations and unknown warnings.
    pub fn all() -> Self {
        Self { selected: None }
    }

    /// Creates a pass validating only `kind` before lowering loses source spans.
    pub fn for_kind(kind: AnnotationKind) -> Self {
        Self {
            selected: Some(kind),
        }
    }

    /// Inspects `ast` and appends annotation diagnostics into `bag`.
    pub fn run(&self, ast: &crate::typed_ast::Specification, bag: &mut DiagnosticBag) {
        Self::check(self.selected.as_slice(), ast, bag);
    }

    pub(crate) fn check(
        kinds: &[AnnotationKind],
        ast: &crate::typed_ast::Specification,
        bag: &mut DiagnosticBag,
    ) {
        let mut checker = check::Checker::for_annotations(kinds);
        if kinds.is_empty() {
            checker.collect_declared(&ast.0, &mut Vec::new());
        }
        checker.definitions(&ast.0);
        bag.extend(checker.finish());
    }
}

/// Checks annotations in a parsed typed AST without performing IO or lowering it.
pub fn lint(ast: &crate::typed_ast::Specification) -> Vec<Diagnostic> {
    let mut bag = DiagnosticBag::new();
    AnnotationLintPass::all().run(ast, &mut bag);
    bag.into_sorted()
}
