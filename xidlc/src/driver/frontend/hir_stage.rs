//! Built-in HIR lowering, versioning, and protocol projection frontend stage.

use crate::diagnostic::DiagnosticRunner;
use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{Artifact, ArtifactFile, ArtifactHir, ArtifactJsonRpcHir, ArtifactRestHir};
use crate::library::MOUNT_PROPERTY;
use crate::targets::{
    ENABLE_METADATA_PROPERTY, HIR_KIND_PROPERTY, Plugin, TARGET_LANG_PROPERTY, VERSION_MAP_PROPERTY,
};
use xidl_parser::hir::ParserProperties;
use xidl_parser::parser::{IncludeResolver, parser_text_with_resolver};
use xidl_parser::pipeline::{CompileOptions, Pipeline, ProjectedHir, VersionedProjection};
use xidl_parser::typed_ast;
use xidl_parser::versioning;

/// Prepared inputs for compiling one already-parsed unit through [`HirGen`].
pub struct CompileUnitInput<'a> {
    /// Parsed typed AST matching `source`.
    pub typed: typed_ast::Specification,
    /// Original or version-rewritten IDL source used for diagnostics.
    pub source: &'a str,
    /// Logical input filename.
    pub input: String,
    /// Merged compiler, target, and unit properties.
    pub props: ParserProperties,
}

/// Built-in frontend stage compiling IDL source into projected IR or debug artifacts.
pub struct HirGen;

impl HirGen {
    /// Default parser properties advertised by the HIR frontend stage.
    pub fn default_properties(&self) -> ParserProperties {
        crate::macros::hashmap! {
            ENABLE_METADATA_PROPERTY => true
        }
    }

    /// Parses and compiles IDL `source` into projected IR or IR debug file artifacts.
    pub fn compile_source(
        &self,
        source: &str,
        input: &str,
        props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let typed = self.parse_source(source, input, &props)?;
        self.compile_typed_ast(CompileUnitInput {
            typed,
            source,
            input: input.to_owned(),
            props,
        })
    }

    /// Compiles an already-parsed typed AST into projected IR or debug file artifacts.
    pub fn compile_typed_ast(&self, unit: CompileUnitInput<'_>) -> IdlcResult<Vec<Artifact>> {
        let target_lang = Self::required_string_prop(&unit.props, TARGET_LANG_PROPERTY)?;
        let mut resolver = Self::include_resolver(&unit.props)?;

        if Plugin::from(target_lang.as_str()) == Plugin::VersionMap {
            return Self::emit_version_map(unit, &mut *resolver);
        }

        let CompileUnitInput {
            typed,
            source,
            input,
            mut props,
        } = unit;
        let diagnostics =
            |error| DiagnosticRunner::new_idl().from_parse_error(source, &input, error);

        let include_http_operations = matches!(
            props.get(HIR_KIND_PROPERTY).and_then(serde_json::Value::as_str),
            Some(value) if value.eq_ignore_ascii_case("http")
        );
        let options =
            CompileOptions::new(&input, props.clone()).with_version_map(include_http_operations);
        let compiled =
            Pipeline::compile_typed_ast(typed, options, &mut *resolver).map_err(diagnostics)?;

        if let Some(version_map) = compiled.version_map {
            props.insert(
                VERSION_MAP_PROPERTY.to_string(),
                serde_json::to_value(version_map)?,
            );
        }
        let mut artifacts = Vec::new();
        for projection in compiled.projections {
            let props = Self::projection_properties(props.clone(), &projection);
            artifacts.push(Self::projection_artifact(
                projection,
                &target_lang,
                &input,
                props,
            )?);
        }
        Ok(artifacts)
    }

    /// Parses IDL source with the include resolver selected by `props`.
    pub fn parse_source(
        &self,
        source: &str,
        input: &str,
        props: &ParserProperties,
    ) -> IdlcResult<typed_ast::Specification> {
        let mut resolver = Self::include_resolver(props)?;
        parser_text_with_resolver(source, Some(input), &mut *resolver)
            .map_err(|error| DiagnosticRunner::new_idl().from_parse_error(source, input, error))
    }

    fn emit_version_map(
        unit: CompileUnitInput<'_>,
        resolver: &mut dyn IncludeResolver,
    ) -> IdlcResult<Vec<Artifact>> {
        let CompileUnitInput {
            typed,
            source,
            input,
            props,
        } = unit;
        let options = CompileOptions::new(&input, props).with_version_map(true);
        let version_map = Pipeline::build_version_map_typed_ast(typed, options, resolver)
            .map_err(|error| DiagnosticRunner::new_idl().from_parse_error(source, &input, error))?;
        let Some(version_map) = version_map.as_ref() else {
            return Err(IdlcError::rpc("xidlc version-map requires a @version enum"));
        };
        let file_name = std::path::Path::new(&input)
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("api");
        let content = xidl_parser::versioning::map::to_json(version_map)
            .map_err(|err| IdlcError::rpc(err.to_string()))?;
        Ok(vec![Artifact::new_file(ArtifactFile {
            path: format!("{file_name}.version-map.json"),
            content,
        })])
    }

    fn required_string_prop(props: &ParserProperties, key: &str) -> IdlcResult<String> {
        let value = props
            .get(key)
            .ok_or_else(|| IdlcError::rpc(format!("hir: missing required property '{key}'")))?;
        serde_json::from_value(value.clone())
            .map_err(|err| IdlcError::rpc(format!("hir: invalid property '{key}': {err}")))
    }

    fn include_resolver(props: &ParserProperties) -> IdlcResult<Box<dyn IncludeResolver>> {
        let mounts = crate::library::mounts_from_property(props.get(MOUNT_PROPERTY))?;
        Ok(crate::library::include_resolver(&mounts))
    }

    fn projection_properties(
        mut props: ParserProperties,
        projection: &VersionedProjection,
    ) -> ParserProperties {
        if let Some(version) = &projection.version {
            props.insert(
                versioning::API_VERSION_PROPERTY.to_string(),
                serde_json::Value::String(version.ident.clone()),
            );
        }
        if !projection.versions.is_empty() {
            let modules = projection
                .versions
                .iter()
                .map(|version| serde_json::Value::String(version.ident.clone()))
                .collect();
            props.insert(
                versioning::API_VERSION_MODULES_PROPERTY.to_string(),
                serde_json::Value::Array(modules),
            );
        }
        props
    }

    fn projection_artifact(
        projection: VersionedProjection,
        target_lang: &str,
        input: &str,
        props: ParserProperties,
    ) -> IdlcResult<Artifact> {
        let plugin = Plugin::from(target_lang);
        Ok(match projection.hir {
            ProjectedHir::Rpc(hir) => {
                if plugin == Plugin::Hir {
                    Artifact::new_file(ArtifactFile {
                        path: input.to_string(),
                        content: serde_json::to_string(&hir)?,
                    })
                } else {
                    Artifact::new_hir(ArtifactHir {
                        lang: target_lang.to_string(),
                        hir,
                        props,
                    })
                }
            }
            ProjectedHir::Http(rest_hir) => {
                if plugin == Plugin::RestHir {
                    Artifact::new_file(ArtifactFile {
                        path: input.replace(".idl", ".rest_hir.json"),
                        content: serde_json::to_string_pretty(&rest_hir)?,
                    })
                } else {
                    Artifact::new_rest_hir(ArtifactRestHir {
                        lang: target_lang.to_string(),
                        rest_hir,
                        props,
                    })
                }
            }
            ProjectedHir::JsonRpc(jsonrpc_hir) => {
                if plugin == Plugin::JsonRpcHir {
                    Artifact::new_file(ArtifactFile {
                        path: input.replace(".idl", ".jsonrpc_hir.json"),
                        content: serde_json::to_string_pretty(&jsonrpc_hir)?,
                    })
                } else {
                    Artifact::new_jsonrpc_hir(ArtifactJsonRpcHir {
                        lang: target_lang.to_string(),
                        jsonrpc_hir,
                        props,
                    })
                }
            }
        })
    }
}
