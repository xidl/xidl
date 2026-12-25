//! Diagnostic passes executed by the parser compilation pipeline.

use crate::annotations::AnnotationKind;
use crate::diagnostic::DiagnosticBag;
use crate::error::ParserResult;
use crate::hir::Specification;
use crate::jsonrpc_hir;
use crate::lint::AnnotationLintPass;
use crate::rest_hir::{self, HttpUnion, ProjectOptions};
use crate::semantic::{ContractBounds, IntegerImports, StructInheritance, UnionCaseLabels};
use crate::typed_ast;
use crate::versioning::{self, VersioningRecord};

/// A read-only diagnostic pass over a parsed [`typed_ast::Specification`].
pub trait AstDiagnosticPass {
    /// Inspects `ast` and appends findings into `bag`.
    fn run(&self, ast: &typed_ast::Specification, bag: &mut DiagnosticBag);
}

/// A read-only diagnostic pass over a lowered [`Specification`].
pub trait HirDiagnosticPass {
    /// Inspects `spec` and appends findings into `bag`.
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag);
}

impl AstDiagnosticPass for AnnotationLintPass {
    fn run(&self, ast: &typed_ast::Specification, bag: &mut DiagnosticBag) {
        AnnotationLintPass::run(self, ast, bag);
    }
}

/// Runs core IDL source-required AST diagnostic passes before HIR lowering.
pub(crate) struct SourceAstPasses;

impl SourceAstPasses {
    /// Runs core IDL AST validation passes into `bag`.
    pub(crate) fn run(ast: &typed_ast::Specification, bag: &mut DiagnosticBag) {
        AnnotationLintPass::check(&[AnnotationKind::Discriminator], ast, bag);
    }
}

/// Validates union case labels on a lowered specification.
pub struct UnionCasePass;

impl HirDiagnosticPass for UnionCasePass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        UnionCaseLabels::collect_diagnostics(&spec.0, bag);
    }
}

/// Validates `@http` union declarations on a lowered specification.
pub struct HttpUnionPass;

impl HirDiagnosticPass for HttpUnionPass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        HttpUnion::collect_diagnostics(&spec.0, true, bag);
    }
}

/// Validates single-base struct inheritance rules on a lowered specification.
pub struct StructInheritancePass;

impl HirDiagnosticPass for StructInheritancePass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        StructInheritance::collect_diagnostics(spec, bag);
    }
}

/// Validates scalar constraints and sequence, map, and array bounds on a lowered specification.
#[derive(Debug, Default, Clone)]
pub struct CollectionBoundsPass {
    imports: IntegerImports,
}

impl CollectionBoundsPass {
    /// Creates a contract-bounds pass using imported integer constants.
    pub fn new(imports: IntegerImports) -> Self {
        Self { imports }
    }
}

impl HirDiagnosticPass for CollectionBoundsPass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        ContractBounds::collect_diagnostics(spec, &self.imports, bag);
    }
}

/// Validates `@version` timelines, lifecycle intervals, and wire-name claims.
pub struct VersioningPass;

impl HirDiagnosticPass for VersioningPass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        let _ = VersioningRecord::collect_diagnostics(spec, bag);
    }
}

/// Validates HTTP/REST projection rules across all exceptions, unions, and interfaces.
#[derive(Debug, Default)]
pub struct RestProtocolPass {
    options: ProjectOptions,
}

impl RestProtocolPass {
    /// Creates an HTTP/REST protocol pass with explicit projection options.
    pub fn new(options: ProjectOptions) -> Self {
        Self { options }
    }
}

impl HirDiagnosticPass for RestProtocolPass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        rest_hir::collect_diagnostics(spec, &self.options, bag);
    }
}

/// Validates JSON-RPC stream and attribute-collision rules across all interfaces.
pub struct JsonRpcProtocolPass;

impl HirDiagnosticPass for JsonRpcProtocolPass {
    fn run(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        jsonrpc_hir::collect_diagnostics(spec, bag);
    }
}

/// Runs core IDL source-level HIR validation passes in order.
pub(crate) struct SourceHirPasses;

impl SourceHirPasses {
    /// Runs core IDL source HIR passes into `bag`.
    pub(crate) fn run(spec: &Specification, bag: &mut DiagnosticBag) {
        UnionCasePass.run(spec, bag);
    }
}

/// Runs HTTP extension source-level AST, HIR, and version-transport passes.
pub(crate) struct HttpSourcePasses;

impl HttpSourcePasses {
    /// Runs HTTP extension AST validation passes into `bag`.
    pub(crate) fn run_ast(ast: &typed_ast::Specification, bag: &mut DiagnosticBag) {
        AnnotationLintPass::check(&[AnnotationKind::Webhooks], ast, bag);
    }

    /// Runs HTTP extension source HIR validation passes into `bag`.
    pub(crate) fn run_hir(spec: &Specification, bag: &mut DiagnosticBag) {
        HttpUnionPass.run(spec, bag);
    }

    /// Validates HTTP wire-transport rules for a declared `@version` parameter.
    pub(crate) fn validate_version_transport(record: &VersioningRecord) -> ParserResult<()> {
        let Some(parameter) = record.parameter() else {
            return Ok(());
        };
        let decl = record.timeline().enum_ident().to_string();
        let validator = rest_hir::VersionParameterValidator::new(parameter);
        validator.validate().map_err(|reason| {
            versioning::VersioningError::MalformedVersionParameter {
                decl: decl.clone(),
                reason,
            }
        })?;
        for (_, version) in record.timeline().iter() {
            validator.validate_value(&version.value).map_err(|reason| {
                versioning::VersioningError::MalformedVersionParameter {
                    decl: format!("{decl}::{}", version.ident),
                    reason,
                }
            })?;
        }
        Ok(())
    }
}
