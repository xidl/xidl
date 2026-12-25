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
}

impl JsonRpcRenderer {
    /// Creates a new JSON-RPC renderer with embedded MiniJinja templates.
    pub fn new() -> IdlcResult<Self> {
        let mut env = templates::new_environment(&TEMPLATES);
        env.add_filter("rust", rust_format_filter);
        env.add_filter("rustfmt", rust_format_filter);
        Ok(Self { env })
    }

    /// Renders a named MiniJinja template with context `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        templates::render_template(&self.env, template, ctx)
    }

    /// Registers sanitized generator properties under the `opt` template global.
    pub fn extend(&mut self, props: &HashMap<String, serde_json::Value>) {
        let template_props = crate::targets::TemplateProperties::sanitize(props);
        self.env
            .add_global("opt", minijinja::Value::from_serialize(&template_props));
    }
}
