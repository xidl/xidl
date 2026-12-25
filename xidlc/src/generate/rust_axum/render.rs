use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::rust_format_filter;
use convert_case::Casing;
use include_dir::{Dir, include_dir};
use minijinja::{Environment, Error, ErrorKind};
use serde::Serialize;
use xidl_parser::rest_hir::RestHirDocument;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/rust_axum/templates");

/// Rendered Rust Axum source fragments.
#[derive(Default)]
pub struct RustAxumRenderOutput {
    /// Rendered Rust source blocks in emission order.
    pub source: Vec<String>,
}

/// Renders an HIR node into Rust Axum source fragments.
pub trait RustAxumRender {
    /// Renders `self` using `renderer`.
    fn render(&self, renderer: &RustAxumRenderer) -> IdlcResult<RustAxumRenderOutput>;
}

/// Template and model renderer for the Rust Axum HTTP target.
pub struct RustAxumRenderer {
    env: Environment<'static>,
    rest_hir: Option<RestHirDocument>,
    pub(crate) models: crate::generate::rust::RustRenderer,
}

impl RustAxumRenderer {
    /// Creates a new Rust Axum renderer with embedded MiniJinja templates.
    pub fn new() -> IdlcResult<Self> {
        let mut env = Environment::new();
        env.set_loader(|name| load_template(name).map(Some));
        env.add_filter("rustfmt", rust_format_filter);
        env.add_filter("to_case", to_case);
        Ok(Self {
            env,
            rest_hir: None,
            models: crate::generate::rust::RustRenderer::new(Default::default())?
                .with_runtime("::xidl_rust_axum"),
        })
    }

    /// Renders a named MiniJinja template with serialization context `ctx`.
    pub fn render_template<T: Serialize>(&self, template: &str, ctx: &T) -> IdlcResult<String> {
        self.env
            .get_template(template)
            .map_err(|err| IdlcError::template(err.to_string()))?
            .render(ctx)
            .map_err(|err| IdlcError::template(err.to_string()))
    }

    /// Attaches generator properties and the projected REST HIR document.
    pub fn extend(
        &mut self,
        props: &std::collections::HashMap<String, serde_json::Value>,
        rest_hir: RestHirDocument,
    ) {
        self.models.set_deprecated_references(&rest_hir.spec);
        self.rest_hir = Some(rest_hir);
        self.env
            .add_global("opt", minijinja::Value::from_serialize(props));
    }

    /// Returns the attached REST HIR document or a missing-document error.
    pub fn rest_hir(&self) -> IdlcResult<RestHirDocument> {
        self.rest_hir
            .clone()
            .ok_or_else(|| IdlcError::rpc("missing rest_hir in rust axum renderer".to_string()))
    }
}

fn load_template(name: &str) -> std::result::Result<String, Error> {
    let file = TEMPLATES.get_file(name).ok_or_else(|| {
        Error::new(
            ErrorKind::TemplateNotFound,
            format!("missing template {name}"),
        )
    })?;
    file.contents_utf8().map(str::to_owned).ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidOperation,
            format!("template {name} is not valid utf-8"),
        )
    })
}

fn to_case(name: &str, case: &str) -> String {
    match case {
        "camel" => name.to_case(convert_case::Case::Camel),
        "snake_case" => name.to_case(convert_case::Case::Snake),
        _ => name.to_string(),
    }
}
