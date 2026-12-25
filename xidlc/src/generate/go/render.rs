use crate::error::IdlcResult;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;
use xidl_parser::hir::ParserProperties;

use super::GoRenderOutput;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/go/templates");

/// MiniJinja template renderer for Go model definitions.
pub struct GoRenderer {
    env: Environment<'static>,
}

impl GoRenderer {
    /// Creates a new Go renderer configured with sanitized template `properties`.
    pub fn new(properties: &ParserProperties) -> IdlcResult<Self> {
        let mut env = templates::new_environment(&TEMPLATES);
        env.set_keep_trailing_newline(true);
        let template_props = crate::targets::TemplateProperties::sanitize(properties);
        env.add_global("opt", minijinja::Value::from_serialize(&template_props));
        Ok(Self { env })
    }

    /// Renders the root Go file template from `output`.
    pub fn render_spec(&self, output: &GoRenderOutput) -> IdlcResult<String> {
        self.render_template("spec.go.j2", output)
    }

    /// Renders a named Go template with context `ctx`.
    pub fn render_template<S: Serialize>(&self, name: &str, ctx: &S) -> IdlcResult<String> {
        templates::render_template(&self.env, name, ctx)
    }
}
