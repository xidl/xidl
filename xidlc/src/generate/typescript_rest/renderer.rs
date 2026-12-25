use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::typescript::TypescriptRenderer;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;

static TEMPLATES: Dir<'_> =
    include_dir!("$CARGO_MANIFEST_DIR/src/generate/typescript_rest/templates");

/// Template renderer owning the TypeScript REST HTTP templates.
pub struct TypescriptRestRenderer {
    env: Environment<'static>,
    properties: HashMap<String, serde_json::Value>,
}

impl TypescriptRestRenderer {
    /// Creates a renderer backed by `typescript_rest/templates` with shared TS macros.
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

    /// Renders `template` using `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        templates::render_template(&self.env, template, ctx)
    }

    /// Registers generator properties under the `opt` template global.
    pub fn extend(&mut self, props: &HashMap<String, serde_json::Value>) {
        let template_props = crate::targets::TemplateProperties::sanitize(props);
        self.env
            .add_global("opt", minijinja::Value::from_serialize(&template_props));
        self.properties = props.clone();
    }

    /// Returns every imported unit prefix declared for this compilation unit.
    pub fn imported_units(&self) -> Vec<String> {
        crate::generate::utils::imported_units(&self.properties)
    }
}
