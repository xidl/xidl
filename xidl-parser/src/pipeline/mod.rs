//! Unidirectional compilation pipeline from IDL source to projected IR.
//!
//! Coordinates parsing, diagnostic passes, HIR lowering, semantic analysis,
//! version projection, version-map construction, and protocol projection in a
//! single pass without cyclic dependencies inside lower layers.

mod diagnose;
mod passes;
#[cfg(test)]
mod tests;
mod types;
mod version_map_http;
mod versioned_include;

use crate::diagnostic::DiagnosticBag;
use crate::error::{ParseError, ParserResult};
use crate::hir::{ParserProperties, Specification, VersionParameter};
use crate::jsonrpc_hir;
use crate::parser::{FsIncludeResolver, IncludeResolver, parser_text_with_resolver};
use crate::rest_hir;
use crate::semantic;
use crate::typed_ast;
use crate::versioning::map::{MapOptions, VersionMap};
use crate::versioning::{self, VersionDef, VersioningRecord};
use serde_json::Value;
use std::path::Path;

pub use diagnose::DiagnoseOptions;
pub use passes::{
    CollectionBoundsPass, HttpUnionPass, JsonRpcProtocolPass, RestProtocolPass,
    StructInheritancePass, UnionCasePass, VersioningPass,
};
use passes::{SourceAstPasses, SourceHirPasses};
pub use types::{
    CompileOptions, CompiledUnit, HirProjectionKind, ProjectedHir, VersionedProjection,
};
use versioned_include::VersionedIncludes;

/// Coordinates syntax, AST, HIR, semantic, versioning, and protocol passes.
pub struct Pipeline;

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
        let source_spec = Self::lower_source_with_bag(typed, &options.path, resolver, &mut bag)?;
        let layout = versioning::VersionLayout::from_properties(&options.properties)?;
        let selection = versioning::selection_from_properties(&options.properties)?;
        let integer_imports = semantic::IntegerImports::from_properties(&options.properties)?;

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
        Self::validate_version_transport(&record)?;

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
        let source_spec = Self::lower_source_with_bag(typed, &options.path, resolver, &mut bag)?;
        let Some(record) = VersioningRecord::analyze(&source_spec)? else {
            return Ok(None);
        };
        Self::validate_version_transport(&record)?;
        let contract = options
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| options.path.to_string_lossy().into_owned());
        let integer_imports = semantic::IntegerImports::from_properties(&options.properties)?;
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
        Self::lower_source_with_bag(value, path, resolver, &mut bag)
    }

    /// Lowers a typed AST through source validation, versioning validation, and semantic analysis.
    pub fn lower_spec(
        value: typed_ast::Specification,
        properties: &ParserProperties,
        path: &Path,
        resolver: &mut dyn IncludeResolver,
    ) -> ParserResult<Specification> {
        let mut bag = DiagnosticBag::new();
        let spec = Self::lower_source_with_bag(value, path, resolver, &mut bag)?;
        if let Some(record) = VersioningRecord::analyze(&spec)? {
            Self::validate_version_transport(&record)?;
        }
        let imports = semantic::IntegerImports::from_properties(properties)?;
        Self::finalize(spec, &imports)
    }

    /// Lowers a typed AST using the default filesystem resolver.
    pub fn lower_spec_default(value: typed_ast::Specification) -> ParserResult<Specification> {
        let mut resolver = FsIncludeResolver;
        let mut includes = VersionedIncludes::new(&mut resolver, None);
        let mut bag = DiagnosticBag::new();
        SourceAstPasses::run(&value, &mut bag);
        Self::check_ast_bag(&bag)?;
        let spec = Specification::lower_raw(value, &mut includes)?;
        SourceHirPasses::run(&spec, &mut bag);
        bag.check_errors()?;
        if let Some(record) = VersioningRecord::analyze(&spec)? {
            Self::validate_version_transport(&record)?;
        }
        Self::finalize(spec, &semantic::IntegerImports::default())
    }

    fn lower_source_with_bag(
        value: typed_ast::Specification,
        path: &Path,
        resolver: &mut dyn IncludeResolver,
        bag: &mut DiagnosticBag,
    ) -> ParserResult<Specification> {
        SourceAstPasses::run(&value, bag);
        Self::check_ast_bag(bag)?;
        let current = Self::current_path(path);
        let mut includes = VersionedIncludes::new(resolver, current);
        let spec = Specification::lower_raw(value, &mut includes)?;
        SourceHirPasses::run(&spec, bag);
        bag.check_errors()?;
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

    fn validate_version_transport(record: &VersioningRecord) -> ParserResult<()> {
        let Some(parameter) = record.parameter() else {
            return Ok(());
        };
        let decl = record.timeline().enum_ident().to_string();
        rest_hir::validate_version_parameter(parameter).map_err(|reason| {
            versioning::VersioningError::MalformedVersionParameter {
                decl: decl.clone(),
                reason,
            }
        })?;
        for (_, version) in record.timeline().iter() {
            rest_hir::validate_version_parameter_value(parameter, &version.value).map_err(
                |reason| versioning::VersioningError::MalformedVersionParameter {
                    decl: format!("{decl}::{}", version.ident),
                    reason,
                },
            )?;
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

    fn build_versioned_projections(
        source: &Specification,
        record: &VersioningRecord,
        request: &ProjectionRequest<'_>,
    ) -> ParserResult<Vec<VersionedProjection>> {
        let versions = versioning::selected_versions(request.selection, record)?;
        let version_parameter = record.parameter();
        let version_values = |defs: &[VersionDef]| {
            defs.iter()
                .filter(|_| version_parameter.is_some())
                .map(|def| (def.ident.clone(), def.value.clone()))
                .collect::<Vec<_>>()
        };
        match request.layout {
            versioning::VersionLayout::Merged => {
                let selected = versions
                    .iter()
                    .filter_map(|version| record.timeline().get(*version).cloned())
                    .collect::<Vec<_>>();
                let values = version_values(&selected);
                let spec = record.merge_source(source, &versions)?;
                let spec = Self::finalize_projection(spec, request.integer_imports)?;
                Ok(vec![VersionedProjection {
                    versions: selected,
                    version: None,
                    hir: Self::project_hir(spec, request.properties, version_parameter, values)?,
                }])
            }
            versioning::VersionLayout::PerVersion => {
                let mut projections = Vec::new();
                for version in versions {
                    let spec = record.project_source(source, version)?;
                    let spec = Self::finalize_projection(spec, request.integer_imports)?;
                    let definition = record.timeline().get(version).cloned();
                    let values = definition
                        .iter()
                        .filter(|_| version_parameter.is_some())
                        .map(|def| (def.ident.clone(), def.value.clone()))
                        .collect();
                    projections.push(VersionedProjection {
                        versions: definition.clone().into_iter().collect(),
                        version: definition,
                        hir: Self::project_hir(
                            spec,
                            request.properties,
                            version_parameter,
                            values,
                        )?,
                    });
                }
                Ok(projections)
            }
        }
    }

    fn project_hir(
        spec: Specification,
        properties: &ParserProperties,
        version_parameter: Option<&VersionParameter>,
        version_values: Vec<(String, String)>,
    ) -> ParserResult<ProjectedHir> {
        match Self::hir_projection_kind(properties) {
            HirProjectionKind::Rpc => Ok(ProjectedHir::Rpc(spec)),
            HirProjectionKind::Http => {
                let options = rest_hir::ProjectOptions {
                    version_parameter: version_parameter.cloned(),
                    version_values,
                };
                rest_hir::project_with_options(&spec, &options).map(ProjectedHir::Http)
            }
            HirProjectionKind::JsonRpc => jsonrpc_hir::project(&spec).map(ProjectedHir::JsonRpc),
        }
    }

    fn finalize_projection(
        mut spec: Specification,
        imports: &semantic::IntegerImports,
    ) -> ParserResult<Specification> {
        semantic::IntegerDeclarations::normalize(&mut spec, imports)?;
        Self::finalize(spec, imports)
    }

    fn finalize(
        mut spec: Specification,
        imports: &semantic::IntegerImports,
    ) -> ParserResult<Specification> {
        semantic::CollectionBounds::normalize(&mut spec, imports)?;
        semantic::Analysis::structure(&mut spec)?;
        Ok(spec)
    }

    fn current_path(path: &Path) -> Option<String> {
        path.to_str().map(str::to_string)
    }

    fn hir_projection_kind(properties: &ParserProperties) -> HirProjectionKind {
        match properties.get("hir_kind").and_then(Value::as_str) {
            Some(value) if value.eq_ignore_ascii_case("http") => HirProjectionKind::Http,
            Some(value)
                if value.eq_ignore_ascii_case("jsonrpc")
                    || value.eq_ignore_ascii_case("json-rpc") =>
            {
                HirProjectionKind::JsonRpc
            }
            _ => HirProjectionKind::Rpc,
        }
    }
}
