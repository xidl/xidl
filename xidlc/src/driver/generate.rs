use super::File;
use super::properties::GenerationProperties;
use super::session_pool::SessionPool;
use crate::error::{IdlcError, IdlcResult};
use crate::generate::hir_gen::HirGen;
use crate::generate::typed_ast_gen::TypedAstGen;
use crate::jsonrpc::{
    Artifact, ArtifactHir, ArtifactJsonRpcHir, ArtifactRestHir, Codegen, CodegenInput, Plugin,
};
use crate::library::PluginSession;
use crate::macros::log_info;
use crate::units::{Unit, UnitGraph};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use xidl_parser::hir::ParserProperties;

/// Coordinates the built-in HIR stage and target generator sessions.
pub struct Generator {
    lang: String,
    sessions: SessionPool,
}

impl Generator {
    /// Creates a generator for `lang`.
    pub fn new(lang: String) -> Self {
        Self::with_sessions(lang, SessionPool::new())
    }

    /// Creates a generator that resolves `plugins` before external `PATH` lookup.
    pub(super) fn with_plugins(lang: String, plugins: PluginSession) -> Self {
        Self::with_sessions(lang, SessionPool::with_plugins(plugins))
    }

    pub(super) fn with_sessions(lang: String, sessions: SessionPool) -> Self {
        Self { lang, sessions }
    }

    /// Finish generation before writing dependencies, since a later root may
    /// reject the selection. Keep each unit's files together for output merging.
    pub(super) fn generate_units(
        &mut self,
        graph: &UnitGraph,
        props: &ParserProperties,
    ) -> IdlcResult<Vec<Vec<File>>> {
        graph
            .units()
            .iter()
            .map(|unit| {
                let props = GenerationProperties::for_unit(graph, unit, props);
                self.generate_unit(graph, unit, props)
            })
            .collect()
    }

    /// Generates one prepared unit with its resolved import properties.
    pub(crate) fn generate_unit(
        &mut self,
        graph: &UnitGraph,
        unit: &Unit,
        mut props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        GenerationProperties::apply_unit_imports(graph, unit, &mut props)?;
        self.generate_from_unit(unit, props)
    }

    /// Generates artifacts from IDL source, parsing the source once.
    pub fn generate_from_idl(
        &mut self,
        source: &str,
        path: &Path,
        props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        log_info!("generate for idl");
        let input = path.to_string_lossy();
        let typed_ast = HirGen.parse_source(source, input.as_ref(), &props)?;
        self.generate_from_typed_ast(source, typed_ast, path, props)
    }

    /// Generates artifacts from a typed AST that already matches `source`.
    pub fn generate_from_typed_ast(
        &mut self,
        source: &str,
        typed_ast: xidl_parser::typed_ast::Specification,
        path: &Path,
        props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        if Plugin::from(self.lang.as_str()) == Plugin::TypedAst {
            crate::generate::versioning::reject_version_selection("typed-ast", &props)
                .map_err(|err| IdlcError::rpc(err.to_string()))?;
            let file = TypedAstGen
                .emit(&typed_ast, path.to_string_lossy().into_owned())
                .map_err(|err| IdlcError::rpc(err.to_string()))?;
            return Ok(vec![File::from_artifact(file)]);
        }
        let mut target_props = self.get_properties_for_lang()?;
        target_props.extend(self.metadata(source, props));
        let mut hir_props = HirGen
            .get_properties()
            .map_err(|err| IdlcError::rpc(err.to_string()))?;
        hir_props.extend(target_props);
        let artifacts = HirGen.generate_typed_ast(
            typed_ast,
            source,
            path.to_string_lossy().into_owned(),
            hir_props.clone(),
        )?;
        let mut files = Vec::new();
        for artifact in artifacts {
            files.extend(self.expand_artifact(artifact, path, &hir_props)?);
        }
        Ok(files)
    }

    /// Generates artifacts from a resolved compilation unit.
    pub fn generate_from_unit(
        &mut self,
        unit: &Unit,
        props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        self.generate_from_typed_ast(
            unit.source(),
            unit.typed_ast().clone(),
            &unit.generation_input(),
            props,
        )
    }

    fn metadata(
        &self,
        source: &str,
        props: HashMap<String, serde_json::Value>,
    ) -> HashMap<String, serde_json::Value> {
        GenerationProperties::metadata(&self.lang, source, props)
    }

    fn generate_for_lang(
        &mut self,
        lang: &str,
        input_hir: CodegenInput,
        input: &Path,
        base: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        log_info!("generate for lang: {lang}");
        let input_str = input.to_string_lossy();
        let session_properties = self.sessions.properties(lang)?;
        let properties = self.merge_properties(session_properties, base);

        let mut lease = self.sessions.checkout(lang)?;
        let artifacts: Vec<Artifact> = lease
            .session_mut()?
            .generate(input_hir, input_str.to_string(), properties.clone())
            .map_err(|err| IdlcError::rpc(err.to_string()))?;
        self.sessions.reclaim(lease);

        let mut ret = Vec::new();
        for artifact in artifacts {
            ret.extend(self.expand_artifact(artifact, input, &properties)?);
        }
        Ok(ret)
    }

    fn merge_properties(
        &self,
        mut properties: HashMap<String, serde_json::Value>,
        extra: HashMap<String, serde_json::Value>,
    ) -> HashMap<String, serde_json::Value> {
        properties.extend(extra);
        properties
    }

    fn expand_artifact(
        &mut self,
        artifact: Artifact,
        input: &Path,
        properties: &HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        match artifact {
            Artifact::Hir(data) => self.expand_hir_artifact(data, input, properties),
            Artifact::RestHir(data) => self.expand_rest_hir_artifact(data, input, properties),
            Artifact::JsonRpcHir(data) => self.expand_jsonrpc_hir_artifact(data, input, properties),
            Artifact::File(data) => Ok(vec![File::from_artifact(data)]),
        }
    }

    fn expand_hir_artifact(
        &mut self,
        data: ArtifactHir,
        input: &Path,
        properties: &HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        let mut props = properties.clone();
        props.extend(data.props);
        self.generate_for_lang(
            data.lang.as_str(),
            CodegenInput::new_rpc_hir(data.hir),
            input,
            props,
        )
    }

    fn expand_rest_hir_artifact(
        &mut self,
        data: ArtifactRestHir,
        input: &Path,
        properties: &HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        let mut props = properties.clone();
        props.extend(data.props);
        self.generate_for_lang(
            &data.lang,
            CodegenInput::new_rest_hir(data.rest_hir),
            input,
            props,
        )
    }

    fn expand_jsonrpc_hir_artifact(
        &mut self,
        data: ArtifactJsonRpcHir,
        input: &Path,
        properties: &HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<File>> {
        let mut props = properties.clone();
        props.extend(data.props);
        self.generate_for_lang(
            &data.lang,
            CodegenInput::new_jsonrpc_hir(data.jsonrpc_hir),
            input,
            props,
        )
    }

    pub(super) fn get_properties_for_lang(
        &mut self,
    ) -> IdlcResult<HashMap<String, serde_json::Value>> {
        log_info!("get properties for {}", self.lang);
        self.sessions.properties(&self.lang)
    }

    pub(super) fn generate_compilation(
        &mut self,
        graph: &UnitGraph,
        props: ParserProperties,
        roots: &[PathBuf],
    ) -> IdlcResult<Vec<File>> {
        super::compilation::CompilationBuilder::new(&self.lang, roots)?.generate(
            graph,
            props,
            &mut self.sessions,
        )
    }
}
