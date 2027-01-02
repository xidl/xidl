mod definition;
mod integer;
mod layout;
mod names;
mod packages;
mod render;
mod scope;
mod spec;

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, ArtifactFile};
pub(crate) use layout::GoFile;
pub use render::GoRenderer;
pub(crate) use render::format_go_source;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;

pub(crate) use names::GoNames;
pub(crate) use packages::{GoImport, GoPackages};
pub(crate) use scope::GoScope;

/// Typed configuration options controlling Go model generation.
pub(crate) struct GoGeneratorOptions {
    /// Whether IDL interfaces render Go interface types and RPC structs.
    pub(crate) enable_interfaces: bool,
    /// Whether versioned modules are accepted instead of rejected.
    pub(crate) allow_versioned_modules: bool,
    /// Whether standard `encoding/json` tags/imports are emitted alongside `xjson`.
    pub(crate) stdlib_json: bool,
    /// Explicit Go package override, when supplied by a caller.
    pub(crate) package: Option<String>,
}

impl Default for GoGeneratorOptions {
    fn default() -> Self {
        Self {
            enable_interfaces: true,
            allow_versioned_modules: false,
            stdlib_json: false,
            package: None,
        }
    }
}

impl GoGeneratorOptions {
    const ENABLE_INTERFACES_PROPERTY: &'static str = "enable_interfaces";
    const ALLOW_VERSIONED_MODULES_PROPERTY: &'static str = "allow_versioned_modules";
    const STDLIB_JSON_PROPERTY: &'static str = "stdlib_json";
    const PACKAGE_PROPERTY: &'static str = "package";

    /// Parses Go generator options from compiler/pipeline `properties`.
    pub(crate) fn from_properties(properties: &ParserProperties) -> Self {
        Self {
            enable_interfaces: properties
                .get(Self::ENABLE_INTERFACES_PROPERTY)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            allow_versioned_modules: properties
                .get(Self::ALLOW_VERSIONED_MODULES_PROPERTY)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            stdlib_json: properties
                .get(Self::STDLIB_JSON_PROPERTY)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            package: properties
                .get(Self::PACKAGE_PROPERTY)
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
        }
    }

    /// Serializes these options into pipeline properties alongside `enable_metadata`.
    pub(crate) fn into_properties(self, enable_metadata: serde_json::Value) -> ParserProperties {
        let mut props = HashMap::new();
        props.insert(
            Self::ENABLE_INTERFACES_PROPERTY.to_string(),
            serde_json::Value::Bool(self.enable_interfaces),
        );
        props.insert(
            crate::targets::ENABLE_METADATA_PROPERTY.to_string(),
            enable_metadata,
        );
        if self.allow_versioned_modules {
            props.insert(
                Self::ALLOW_VERSIONED_MODULES_PROPERTY.to_string(),
                serde_json::Value::Bool(true),
            );
        }
        if self.stdlib_json {
            props.insert(
                Self::STDLIB_JSON_PROPERTY.to_string(),
                serde_json::Value::Bool(true),
            );
        }
        if let Some(package) = self.package {
            props.insert(
                Self::PACKAGE_PROPERTY.to_string(),
                serde_json::Value::String(package),
            );
        }
        props
    }
}

/// Generates Go model artifacts from `spec` using `properties`.
pub fn generate_with_properties(
    spec: &hir::Specification,
    input_path: &Path,
    properties: &ParserProperties,
) -> IdlcResult<Vec<Artifact>> {
    let options = GoGeneratorOptions::from_properties(properties);
    if !options.allow_versioned_modules {
        crate::generate::versioning::reject_versioned_modules("go", properties)?;
    }
    let GoFile { package, stem } = GoFile::new(input_path, properties, options.package.as_deref())?;
    let filename = format!("{stem}.go");
    let source = spec::render_spec(spec, &package, properties)?;
    Ok(vec![Artifact::new_file(ArtifactFile {
        path: filename,
        content: source,
    })])
}

pub(crate) struct GoCodegen;

impl crate::generate::BuiltinCodegen for GoCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(GoGeneratorOptions::default().into_properties(serde_json::Value::Bool(true)))
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        input: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let hir = input_hir.try_into_rpc_hir()?;
        generate_with_properties(&hir, Path::new(&input), &props)
    }
}

#[derive(Default)]
pub(crate) struct GoRenderState {
    pub(crate) uses_context: bool,
}

pub(crate) struct GoRenderContext {
    pub(crate) package_name: String,
    pub(crate) properties: ParserProperties,
    pub(crate) state: GoRenderState,
    pub(crate) packages: GoPackages,
    names: GoNames,
    renderer: GoRenderer,
    pub(crate) body: String,
}

impl GoRenderContext {
    pub(crate) fn new(
        package_name: String,
        properties: ParserProperties,
        spec: &hir::Specification,
    ) -> IdlcResult<Self> {
        let packages = GoPackages::of(&properties);
        let renderer = GoRenderer::new(&properties)?;
        Ok(Self {
            package_name,
            properties,
            state: GoRenderState::default(),
            packages,
            names: GoNames::collect(spec),
            renderer,
            body: String::new(),
        })
    }

    /// Resolves types and values from one IDL declaration scope.
    pub(crate) fn scope<'a>(&'a self, path: &'a [String]) -> GoScope<'a> {
        GoScope::new(&self.names, &self.packages, path)
    }

    pub(crate) fn push_template<S: Serialize>(&mut self, name: &str, ctx: &S) -> IdlcResult<()> {
        let rendered = self.render_template(name, ctx)?;
        self.body.push_str(&rendered);
        Ok(())
    }

    pub(crate) fn render_template<S: Serialize>(&self, name: &str, ctx: &S) -> IdlcResult<String> {
        self.renderer.render_template(name, ctx)
    }

    pub(crate) fn stdlib_json(&self) -> bool {
        GoGeneratorOptions::from_properties(&self.properties).stdlib_json
    }

    pub(crate) fn require_json(&self) {
        if self.stdlib_json() {
            self.packages.require("json", "encoding/json");
        } else {
            self.packages
                .require("json", "github.com/xidl/xidl/golang/xidl-go-codec");
        }
    }

    pub(crate) fn finish(self, blocks: Vec<String>) -> IdlcResult<String> {
        let stdlib_json = self.stdlib_json();
        let body = blocks.concat();
        let output = GoRenderOutput {
            package_name: self.package_name,
            uses_context: self.state.uses_context,
            imports: self.packages.imports(),
            body,
        };
        let rendered = self.renderer.render_spec(&output)?;
        if stdlib_json {
            format_go_source(&rendered)
        } else {
            Ok(rendered)
        }
    }
}

/// Template context passed to the root Go specification template.
#[derive(Serialize)]
pub struct GoRenderOutput {
    package_name: String,
    uses_context: bool,
    imports: Vec<GoImport>,
    body: String,
}
pub(crate) enum ParamDirection {
    In,
    Out,
    InOut,
}
