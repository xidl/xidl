//! Unidirectional compilation pipeline from IDL source to projected IR.
//!
//! Coordinates parsing, diagnostic passes, HIR lowering, semantic analysis,
//! version projection, version-map construction, and protocol projection in a
//! single pass without cyclic dependencies inside lower layers.

mod diagnose;
mod passes;
mod project;
#[cfg(test)]
mod tests;
mod types;
mod version_map_http;
mod versioned_include;

use crate::diagnostic::DiagnosticBag;
use crate::error::{ParseError, ParserResult};
use crate::hir::{ParserProperties, Specification};
use crate::parser::{FsIncludeResolver, IncludeResolver, parser_text_with_resolver};
use crate::semantic;
use crate::typed_ast;
use crate::versioning::map::{MapOptions, VersionMap};
use crate::versioning::{self, VersioningRecord};
use std::path::Path;

pub use diagnose::DiagnoseOptions;
pub use passes::{
    AstDiagnosticPass, CollectionBoundsPass, HirDiagnosticPass, HttpUnionPass, JsonRpcProtocolPass,
    RestProtocolPass, StructInheritancePass, UnionCasePass, VersioningPass,
};
use passes::{HttpSourcePasses, SourceAstPasses, SourceHirPasses};
pub use types::{
    CompileOptions, CompiledUnit, HirProjectionKind, ProjectedHir, VersionedProjection,
};
use versioned_include::VersionedIncludes;

/// Coordinates syntax, AST, HIR, semantic, versioning, and protocol passes.
pub struct Pipeline;

struct SourceLowering<'a> {
    path: &'a Path,
    resolver: &'a mut dyn IncludeResolver,
    integer_imports: &'a semantic::IntegerImports,
}

struct ProjectionRequest<'a> {
    properties: &'a ParserProperties,
    layout: versioning::VersionLayout,
    selection: Option<&'a versioning::VersionSelection>,
    integer_imports: &'a semantic::IntegerImports,
}

impl Pipeline {
    /// Lowers a typed AST with `properties` and the default filesystem include resolver.
    pub fn lower_typed_ast(
        value: typed_ast::Specification,
        properties: ParserProperties,
        path: impl AsRef<Path>,
    ) -> ParserResult<Specification> {
        let mut resolver = FsIncludeResolver;
        Self::lower_spec(value, &properties, path.as_ref(), &mut resolver)
    }

    /// Projects a typed AST with `properties` using the default include resolver.
    pub fn project_typed_ast(
        value: typed_ast::Specification,
        properties: ParserProperties,
        path: impl AsRef<Path>,
    ) -> ParserResult<ProjectedHir> {
        let mut projections = Self::project_typed_ast_versions(value, properties, path)?;
        match projections.len() {
            1 => Ok(projections.remove(0).hir),
            _ => Err(ParseError::Message(
                "xidl versioning: per-version layout requires project_typed_ast_versions"
                    .to_string(),
            )),
        }
    }

    /// Projects a typed AST once per selected version using the default include resolver.
    pub fn project_typed_ast_versions(
        value: typed_ast::Specification,
        properties: ParserProperties,
        path: impl AsRef<Path>,
    ) -> ParserResult<Vec<VersionedProjection>> {
        let mut resolver = FsIncludeResolver;
        let options = CompileOptions::new(path.as_ref(), properties);
        Self::compile_typed_ast(value, options, &mut resolver).map(|unit| unit.projections)
    }

    /// Compiles raw IDL `source` in a single parse and lowering pass.
    pub fn compile_source(
        source: &str,
        options: CompileOptions,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<CompiledUnit> {
        let current = Self::current_path(&options.path);
        let typed = parser_text_with_resolver(source, current.as_deref(), resolver)?;
        Self::compile_typed_ast(typed, options, resolver)
    }

    /// Compiles an already-parsed [`typed_ast::Specification`] in one pass.
    pub fn compile_typed_ast(
        typed: typed_ast::Specification,
        options: CompileOptions,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<CompiledUnit> {
        let mut bag = DiagnosticBag::new();
        let layout = versioning::VersionLayout::from_properties(&options.properties)?;
        let selection = versioning::selection_from_properties(&options.properties)?;
        let integer_imports = semantic::IntegerImports::from_properties(&options.properties)?;
        let mut lowering = SourceLowering {
            path: &options.path,
            resolver,
            integer_imports: &integer_imports,
        };
        let source_spec = Self::lower_source_with_bag(typed, &mut lowering, &mut bag)?;

        let Some(record) = VersioningRecord::analyze(&source_spec)? else {
            if let Some(selection) = &selection {
                return Err(versioning::unversioned_selection_error(selection));
            }
            let spec = Self::finalize_projection(source_spec, &integer_imports)?;
            let hir = Self::project_hir(spec, &options.properties, None, Vec::new())?;
            return Ok(CompiledUnit {
                projections: vec![VersionedProjection {
                    versions: Vec::new(),
                    version: None,
                    hir,
                }],
                version_map: None,
                diagnostics: bag,
            });
        };
        HttpSourcePasses::validate_version_transport(&record)?;

        let projections = Self::build_versioned_projections(
            &source_spec,
            &record,
            &ProjectionRequest {
                properties: &options.properties,
                layout,
                selection: selection.as_ref(),
                integer_imports: &integer_imports,
            },
        )?;

        let version_map = if options.include_version_map {
            let contract = options
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
                .unwrap_or_else(|| options.path.to_string_lossy().into_owned());
            Some(Self::version_map_from_spec(
                &source_spec,
                &record,
                MapOptions {
                    contract,
                    include_http_operations: options.include_http_operations,
                    integer_imports: integer_imports.clone(),
                },
            )?)
        } else {
            None
        };

        Ok(CompiledUnit {
            projections,
            version_map,
            diagnostics: bag,
        })
    }

    /// Builds only the [`VersionMap`] for `source` in a single parse and lowering pass.
    pub fn build_version_map(
        source: &str,
        options: CompileOptions,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<Option<VersionMap>> {
        let current = Self::current_path(&options.path);
        let typed = parser_text_with_resolver(source, current.as_deref(), resolver)?;
        Self::build_version_map_typed_ast(typed, options, resolver)
    }

    /// Builds only the [`VersionMap`] for an already-parsed specification.
    ///
    /// Parsing, source validation, and HIR lowering happen once before this
    /// call, so callers that already hold a typed AST do not parse the source
    /// again.
    pub fn build_version_map_typed_ast(
        typed: typed_ast::Specification,
        options: CompileOptions,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<Option<VersionMap>> {
        let mut bag = DiagnosticBag::new();
        let integer_imports = semantic::IntegerImports::from_properties(&options.properties)?;
        let mut lowering = SourceLowering {
            path: &options.path,
            resolver,
            integer_imports: &integer_imports,
        };
        let source_spec = Self::lower_source_with_bag(typed, &mut lowering, &mut bag)?;
        let Some(record) = VersioningRecord::analyze(&source_spec)? else {
            return Ok(None);
        };
        HttpSourcePasses::validate_version_transport(&record)?;
        let contract = options
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| options.path.to_string_lossy().into_owned());
        Self::version_map_from_spec(
            &source_spec,
            &record,
            MapOptions {
                contract,
                include_http_operations: options.include_http_operations,
                integer_imports,
            },
        )
        .map(Some)
    }

    /// Lowers source declarations without evaluating integer constants or version projection.
    pub fn lower_source_spec(
        value: typed_ast::Specification,
        path: &Path,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<Specification> {
        let mut bag = DiagnosticBag::new();
        let imports = semantic::IntegerImports::default();
        let mut lowering = SourceLowering {
            path,
            resolver,
            integer_imports: &imports,
        };
        Self::lower_source_with_bag(value, &mut lowering, &mut bag)
    }

    /// Lowers a typed AST through source validation, versioning validation, and semantic analysis.
    pub fn lower_spec(
        value: typed_ast::Specification,
        properties: &ParserProperties,
        path: &Path,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<Specification> {
        let mut bag = DiagnosticBag::new();
        let imports = semantic::IntegerImports::from_properties(properties)?;
        let mut lowering = SourceLowering {
            path,
            resolver,
            integer_imports: &imports,
        };
        let spec = Self::lower_source_with_bag(value, &mut lowering, &mut bag)?;
        if let Some(record) = VersioningRecord::analyze(&spec)? {
            HttpSourcePasses::validate_version_transport(&record)?;
        }
        let spec = Self::finalize(spec, &imports)?;
        semantic::StructFields::validate(&spec, properties)?;
        Ok(spec)
    }

    /// Lowers a typed AST using the default filesystem resolver.
    pub fn lower_spec_default(value: typed_ast::Specification) -> ParserResult<Specification> {
        let mut resolver = FsIncludeResolver;
        Self::lower_spec(
            value,
            &ParserProperties::default(),
            Path::new(""),
            &mut resolver,
        )
    }

    fn lower_source_with_bag(
        value: typed_ast::Specification,
        lowering: &mut SourceLowering<'_>,
        bag: &mut DiagnosticBag,
    ) -> ParserResult<Specification> {
        SourceAstPasses::run(&value, bag);
        HttpSourcePasses::run_ast(&value, bag);
        Self::check_ast_bag(bag)?;
        let current = Self::current_path(lowering.path);
        let mut includes =
            VersionedIncludes::new(lowering.resolver, current, lowering.integer_imports.clone());
        let spec = Specification::lower_raw(value, &mut includes)?;
        SourceHirPasses::run(&spec, bag);
        HttpSourcePasses::run_hir(&spec, bag);
        ParseError::check_diagnostics(bag)?;
        Ok(spec)
    }

    fn check_ast_bag(bag: &DiagnosticBag) -> ParserResult<()> {
        if let Some(diagnostic) = bag
            .as_slice()
            .iter()
            .find(|item| item.severity == crate::diagnostic::Severity::Error)
        {
            return Err(ParseError::Message(format!(
                "xidl annotation at bytes {}..{}: {}",
                diagnostic.span.start, diagnostic.span.end, diagnostic.message
            )));
        }
        Ok(())
    }

    pub(crate) fn version_map_from_spec(
        spec: &Specification,
        record: &VersioningRecord,
        options: MapOptions,
    ) -> ParserResult<VersionMap> {
        versioning::map::from_spec_with_operations(
            spec,
            record,
            options,
            version_map_http::collect_operations,
        )
    }

    fn current_path(path: &Path) -> Option<String> {
        (!path.as_os_str().is_empty())
            .then(|| path.to_str().map(str::to_string))
            .flatten()
    }
}
