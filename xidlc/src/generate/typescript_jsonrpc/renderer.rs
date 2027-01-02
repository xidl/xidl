use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::typescript::TypescriptRenderer;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;

static TEMPLATES: Dir<'_> =
    include_dir!("$CARGO_MANIFEST_DIR/src/generate/typescript_jsonrpc/templates");

/// Template renderer for the TypeScript JSON-RPC 2.0 target.
pub struct TypescriptJsonRpcRenderer {
    env: Environment<'static>,
    properties: HashMap<String, serde_json::Value>,
}

impl TypescriptJsonRpcRenderer {
    /// Creates a renderer backed by `typescript_jsonrpc/templates` and shared TS macros.
    pub fn new() -> IdlcResult<Self> {
        let mut env = Environment::new();
        env.set_loader(|name| {
            if name == "base_macros.j2" {
                templates::load_template(TypescriptRenderer::templates(), "macros.j2").map(Some)
            } else {
                templates::load_template(&TEMPLATES, name).map(Some)
            }
        });
        Ok(Self {
            env,
            properties: HashMap::new(),
        })
    }

    /// Renders `template` with serializable context `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        templates::render_template(&self.env, template, ctx)
    }

    /// Registers sanitized generator properties under the `opt` template global.
    pub fn extend(&mut self, props: &HashMap<String, serde_json::Value>) {
        let template_props = crate::targets::TemplateProperties::sanitize(props);
        self.env
            .add_global("opt", minijinja::Value::from_serialize(&template_props));
        self.properties = props.clone();
    }

    /// Returns imported unit prefixes referenced by `definitions`.
    pub fn referenced_imports(&self, definitions: &[String]) -> Vec<String> {
        crate::generate::utils::referenced_imports(&self.properties, definitions, ".")
    }
}
