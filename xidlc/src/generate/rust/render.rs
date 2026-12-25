use std::collections::HashMap;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::filter::is_upper_case;
use crate::generate::utils::rust_format_filter;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;
use xidl_parser::hir;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/rust/templates");

const DEFAULT_BOUNDED_RUNTIME: &str = "::xidl_rust";

/// Resolves IDL scoped names into Rust paths for type and constant rendering.
pub(crate) trait RustScopedNameResolver {
    /// Renders a scoped name in type position.
    fn resolve_type(&self, name: &hir::ScopedName) -> String;

    /// Renders a scoped name in constant expression position.
    fn resolve_const(&self, name: &hir::ScopedName) -> String {
        self.resolve_type(name)
    }
}

/// Default scoped-name resolver that renders IDL scoped names directly.
pub(crate) struct DefaultRustNameResolver;

impl RustScopedNameResolver for DefaultRustNameResolver {
    fn resolve_type(&self, name: &hir::ScopedName) -> String {
        super::util::rust_scoped_name(name)
    }
}

/// Active module path and scoped-name resolver for one Rust rendering site.
#[derive(Clone, Copy)]
pub(crate) struct RustRenderScope<'a> {
    pub(crate) module_path: &'a [String],
    pub(crate) resolver: &'a dyn RustScopedNameResolver,
}

impl<'a> RustRenderScope<'a> {
    /// Builds a scope using the default direct scoped-name resolver.
    pub(crate) fn default_in(module_path: &'a [String]) -> Self {
        static DEFAULT: DefaultRustNameResolver = DefaultRustNameResolver;
        Self::with_resolver(module_path, &DEFAULT)
    }

    /// Builds a scope with a caller-supplied scoped-name resolver.
    pub(crate) fn with_resolver(
        module_path: &'a [String],
        resolver: &'a dyn RustScopedNameResolver,
    ) -> Self {
        Self {
            module_path,
            resolver,
        }
    }

    /// Resolves a scoped name in type position.
    pub(crate) fn resolve_type(&self, name: &hir::ScopedName) -> String {
        self.resolver.resolve_type(name)
    }
}

/// Rendered Rust source blocks produced by a [`RustRender`] implementation.
#[derive(Default)]
pub struct RustRenderOutput {
    /// Rendered source fragments in declaration order.
    pub source: Vec<String>,
}

#[derive(Serialize)]
struct RustModuleTemplate<'a> {
    ident: String,
    attrs: &'a [String],
    definitions: &'a [String],
}

#[derive(Serialize)]
struct RustSpecTemplate<'a> {
    definitions: &'a [String],
    imports: &'a [String],
}

impl RustRenderOutput {
    /// Creates an empty render output.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Appends one rendered source fragment and returns the updated output.
    pub fn push_source(mut self, value: String) -> Self {
        self.source.push(value);
        self
    }

    /// Extends this output with all source fragments from `other`.
    pub fn extend(&mut self, other: RustRenderOutput) {
        self.source.extend(other.source);
    }
}

/// Renders an HIR node into Rust source fragments.
pub trait RustRender {
    /// Renders `self` using `renderer`.
    fn render(&self, renderer: &RustRenderer) -> IdlcResult<RustRenderOutput>;
}

/// Template and type renderer for the Rust model target.
pub struct RustRenderer {
    env: Environment<'static>,
    properties: HashMap<String, serde_json::Value>,
    deprecated: super::deprecation::DeprecatedReferences,
    pub(super) runtime: Option<String>,
    pub(super) bounded_runtime: String,
}

impl RustRenderer {
    /// Constructs a new Rust renderer configured with generator `attribute` properties.
    pub fn new(attribute: HashMap<String, serde_json::Value>) -> IdlcResult<Self> {
        let mut env = templates::new_environment(&TEMPLATES);
        env.add_function("is_upper", is_upper_case);
        env.add_filter("rustfmt", rust_format_filter);
        let template_props = crate::targets::TemplateProperties::sanitize(&attribute);
        env.add_global("opt", minijinja::Value::from_serialize(&template_props));
        let bounded_runtime = Self::parse_bounded_runtime(&attribute)?;
        Ok(Self {
            env,
            properties: attribute,
            deprecated: super::deprecation::DeprecatedReferences::default(),
            runtime: None,
            bounded_runtime,
        })
    }

    fn parse_bounded_runtime(attribute: &HashMap<String, serde_json::Value>) -> IdlcResult<String> {
        let Some(value) = attribute.get("bounded_runtime") else {
            return Ok(DEFAULT_BOUNDED_RUNTIME.to_string());
        };
        let path = value.as_str().ok_or_else(|| {
            IdlcError::rpc("rust property 'bounded_runtime' must be a Rust crate path string")
        })?;
        let trimmed = path.strip_prefix("::").unwrap_or(path);
        let valid = !trimmed.is_empty()
            && trimmed.split("::").all(|segment| {
                let mut chars = segment.chars();
                chars
                    .next()
                    .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
                    && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            });
        if !valid {
            return Err(IdlcError::rpc(format!(
                "rust property 'bounded_runtime' has invalid Rust path '{path}'"
            )));
        }
        Ok(path.to_string())
    }

    /// Indexes `@deprecated` declarations in `spec` for lint suppression during rendering.
    pub(crate) fn with_spec(mut self, spec: &xidl_parser::hir::Specification) -> Self {
        self.set_deprecated_references(spec);
        self
    }

    /// Replaces the indexed `@deprecated` declarations with those collected from `spec`.
    pub(crate) fn set_deprecated_references(&mut self, spec: &xidl_parser::hir::Specification) {
        self.deprecated = super::deprecation::DeprecatedReferences::collect(spec);
    }

    /// Returns the `@deprecated` declaration index for the active specification.
    pub(super) fn deprecated(&self) -> &super::deprecation::DeprecatedReferences {
        &self.deprecated
    }

    /// The imported prefixes `definitions` actually reference.
    ///
    /// The rendered definitions already spell every reference, so a prefix
    /// appearing as `<prefix>::` is exactly a type this file reaches into
    /// another unit for.
    pub fn referenced_imports(&self, definitions: &[String]) -> Vec<String> {
        crate::generate::utils::referenced_imports(&self.properties, definitions, "::")
    }

    /// Renders a named MiniJinja template with serialization context `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        templates::render_template(&self.env, template, ctx)
    }

    /// Renders a template and wraps the result as a single [`RustRenderOutput`] source block.
    pub fn render_source_template<T: Serialize>(
        &self,
        template: &str,
        ctx: &T,
    ) -> IdlcResult<RustRenderOutput> {
        self.render_template(template, ctx)
            .map(|rendered| RustRenderOutput::default().push_source(rendered))
    }

    /// Renders a Rust module wrapper around `definitions` with `attrs`.
    pub fn render_module(
        &self,
        ident: &str,
        definitions: &[String],
        attrs: &[String],
    ) -> IdlcResult<String> {
        self.render_template(
            "module.rs.j2",
            &RustModuleTemplate {
                ident: crate::generate::rust::util::rust_ident(ident),
                attrs,
                definitions,
            },
        )
    }

    /// Renders the complete Rust file template from `definitions` and `imports`.
    pub fn render_spec(&self, definitions: &[String], imports: &[String]) -> IdlcResult<String> {
        self.render_template(
            "spec.rs.j2",
            &RustSpecTemplate {
                definitions,
                imports,
            },
        )
    }

    /// Attaches documentation lines to a JSON template context.
    pub fn enrich_ctx(&self, mut ctx: serde_json::Value, doc: &[String]) -> serde_json::Value {
        if let Some(obj) = ctx.as_object_mut() {
            obj.insert("doc".to_string(), serde_json::json!(doc));
        }
        ctx
    }

    /// Attaches an escaped Rust identifier field to a JSON template context.
    pub fn with_ident(&self, mut ctx: serde_json::Value, ident: &str) -> serde_json::Value {
        if let Some(obj) = ctx.as_object_mut() {
            obj.insert(
                "ident".to_string(),
                serde_json::json!(crate::generate::rust::util::rust_ident(ident)),
            );
        }
        ctx
    }

    /// Attaches documentation lines and enclosing `module_path` to a JSON template context.
    pub fn enrich_scoped_ctx(
        &self,
        ctx: serde_json::Value,
        doc: &[String],
        module_path: &[String],
    ) -> serde_json::Value {
        let mut ctx = self.enrich_ctx(ctx, doc);
        if let Some(obj) = ctx.as_object_mut() {
            obj.insert("module_path".to_string(), serde_json::json!(module_path));
        }
        ctx
    }
}
