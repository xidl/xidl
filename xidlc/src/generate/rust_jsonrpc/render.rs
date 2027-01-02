use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::utils::{rust_format_filter, templates};
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/rust_jsonrpc/templates");

/// Rendered Rust JSON-RPC source fragments.
#[derive(Default)]
pub struct JsonRpcRenderOutput {
    /// Rendered source blocks in declaration order.
    pub source: Vec<String>,
}

/// Renders a JSON-RPC HIR node into Rust source fragments.
pub trait JsonRpcRender {
    /// Renders `self` using `renderer`.
    fn render(&self, renderer: &JsonRpcRenderer) -> IdlcResult<JsonRpcRenderOutput>;
}

/// Template renderer for the Rust JSON-RPC target.
pub struct JsonRpcRenderer {
    env: Environment<'static>,
    props: HashMap<String, serde_json::Value>,
    enable_client: bool,
    enable_server: bool,
}

impl JsonRpcRenderer {
    /// Creates a new JSON-RPC renderer with embedded MiniJinja templates.
    pub fn new() -> IdlcResult<Self> {
        let mut env = templates::new_environment(&TEMPLATES);
        env.add_filter("rust", rust_format_filter);
        env.add_filter("rustfmt", rust_format_filter);
        Ok(Self {
            env,
            props: HashMap::new(),
            enable_client: true,
            enable_server: true,
        })
    }

    /// Renders a named MiniJinja template with context `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        templates::render_template(&self.env, template, ctx)
    }

    /// Registers sanitized generator properties under the `opt` template global.
    pub fn extend(&mut self, props: &HashMap<String, serde_json::Value>) {
        self.props = props.clone();
        self.enable_client = props
            .get(crate::targets::ENABLE_CLIENT_PROPERTY)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        self.enable_server = props
            .get(crate::targets::ENABLE_SERVER_PROPERTY)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let template_props = crate::targets::TemplateProperties::sanitize(props);
        self.env
            .add_global("opt", minijinja::Value::from_serialize(&template_props));
    }

    /// Returns the raw generator properties map.
    pub(crate) fn properties(&self) -> &HashMap<String, serde_json::Value> {
        &self.props
    }

    /// Reports whether client wrapper generation is enabled.
    pub(crate) fn enable_client(&self) -> bool {
        self.enable_client
    }

    /// Reports whether server wrapper generation is enabled.
    pub(crate) fn enable_server(&self) -> bool {
        self.enable_server
    }
}
