//! Build the same whole-compilation input for generators and external linters.

use super::File;
use super::properties::GenerationProperties;
use super::session_pool::SessionPool;
use crate::error::{IdlcError, IdlcResult};
use crate::generate::hir_gen::HirGen;
use crate::jsonrpc::{
    Artifact, COMPILATION_FORMAT, CodegenInput, CompilationInput, CompilationUnit, UnitImport,
    VersionInput,
};
use crate::units::{Unit, UnitGraph};
use std::collections::BTreeSet;
use std::path::PathBuf;
use xidl_parser::hir::ParserProperties;

pub(crate) struct CompilationBuilder<'a> {
    lang: &'a str,
    roots: BTreeSet<PathBuf>,
}

impl<'a> CompilationBuilder<'a> {
    pub(crate) fn new(lang: &'a str, roots: &[PathBuf]) -> IdlcResult<Self> {
        let roots = roots
            .iter()
            .map(std::fs::canonicalize)
            .collect::<Result<_, _>>()?;
        Ok(Self { lang, roots })
    }

    pub(super) fn generate(
        &self,
        graph: &UnitGraph,
        props: ParserProperties,
        sessions: &mut SessionPool,
    ) -> IdlcResult<Vec<File>> {
        let compilation = self.build(graph, &props)?;
        let mut lease = sessions.checkout(self.lang)?;
        let artifacts = lease
            .session_mut()?
            .generate(
                CodegenInput::Compilation(Box::new(compilation)),
                String::new(),
                props,
            )
            .map_err(|err| IdlcError::rpc(err.to_string()))?;
        sessions.reclaim(lease);
        artifacts
            .into_iter()
            .map(|artifact| match artifact {
                Artifact::File(file) => Ok(File {
                    path: file.path,
                    content: file.content,
                }),
                _ => Err(IdlcError::rpc(
                    "compilation generator must return file artifacts",
                )),
            })
            .collect()
    }

    pub(crate) fn build(
        &self,
        graph: &UnitGraph,
        props: &ParserProperties,
    ) -> IdlcResult<CompilationInput> {
        let units = graph
            .units()
            .iter()
            .map(|unit| self.compile_unit(graph, unit, props.clone()))
            .collect::<IdlcResult<Vec<_>>>()?;
        Ok(CompilationInput {
            format: COMPILATION_FORMAT,
            units,
        })
    }

    fn compile_unit(
        &self,
        graph: &UnitGraph,
        unit: &Unit,
        props: ParserProperties,
    ) -> IdlcResult<CompilationUnit> {
        let input = unit.generation_input();
        let path = input.to_string_lossy().into_owned();
        let canonical = std::fs::canonicalize(unit.file())?;
        let is_root = self.roots.contains(&canonical);
        let mut props = props;
        if !is_root {
            props.remove(xidl_parser::versioning::API_VERSION_PROPERTY);
            props.remove(xidl_parser::versioning::API_VERSIONS_PROPERTY);
        }
        let mut props = GenerationProperties::metadata(self.lang, unit.source(), props);
        GenerationProperties::apply_unit_imports(graph, unit, &mut props)?;
        let artifacts =
            HirGen.generate_typed_ast(unit.typed_ast().clone(), unit.source(), path, props)?;
        let mut version_map = None;
        let mut inputs = Vec::new();
        for artifact in artifacts {
            let (input, properties) = match artifact {
                Artifact::Hir(data) => (CodegenInput::RpcHir(data.hir), data.props),
                Artifact::RestHir(data) => (CodegenInput::RestHir(data.rest_hir), data.props),
                Artifact::JsonRpcHir(data) => {
                    (CodegenInput::JsonRpcHir(data.jsonrpc_hir), data.props)
                }
                Artifact::File(_) => {
                    return Err(IdlcError::rpc("compilation HIR stage returned a file"));
                }
            };
            if let Some(map) = properties.get("version_map") {
                version_map = Some(serde_json::from_value(map.clone())?);
            }
            inputs.push(VersionInput {
                version: properties
                    .get(xidl_parser::versioning::API_VERSION_PROPERTY)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                input,
            });
        }
        Ok(CompilationUnit {
            id: unit.prefix().to_owned(),
            is_root,
            imports: serde_json::from_value::<Vec<UnitImport>>(graph.import_property(unit))?,
            version_map,
            inputs,
        })
    }
}
