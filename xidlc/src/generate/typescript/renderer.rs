use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/typescript/templates");

/// Template renderer owning the TypeScript definition and Zod templates.
pub struct TypescriptRenderer {
    env: Environment<'static>,
    properties: HashMap<String, serde_json::Value>,
}

impl TypescriptRenderer {
    /// Returns the embedded template directory for TypeScript definitions.
    pub(crate) fn templates() -> &'static Dir<'static> {
        &TEMPLATES
    }

    /// Creates a new TypeScript renderer with embedded MiniJinja templates.
    pub fn new() -> IdlcResult<Self> {
        let env = templates::new_environment(Self::templates());
        Ok(Self {
            env,
            properties: HashMap::new(),
        })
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
        self.properties = props.clone();
    }

    /// Imported units `definitions` reference, by their prefixes.
    pub fn referenced_imports(&self, definitions: &[String]) -> Vec<String> {
        crate::generate::utils::referenced_imports(&self.properties, definitions, ".")
    }

    /// Every unit the file imports, by prefix.
    ///
    /// The model file is the module the rest of the file set imports from, so
    /// it re-exports each unit a reference may name, including one only a
    /// client or server file references.
    pub fn imported_units(&self) -> Vec<String> {
        crate::generate::utils::imported_units(&self.properties)
    }
}
