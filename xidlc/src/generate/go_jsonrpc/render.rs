//! MiniJinja template renderer and `gofmt` post-processor for `go-jsonrpc`.

use crate::error::IdlcResult;
use crate::generate::go::format_go_source;
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;

use super::model::GoJsonRpcSpecView;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/go_jsonrpc/templates");

/// MiniJinja template renderer for Go JSON-RPC 2.0 client and server code.
pub struct GoJsonRpcRenderer {
    env: Environment<'static>,
}

impl GoJsonRpcRenderer {
    /// Creates a new Go JSON-RPC renderer backed by embedded templates.
    pub fn new() -> IdlcResult<Self> {
        let env = templates::new_environment(&TEMPLATES);
        Ok(Self { env })
    }

    /// Renders `spec.go.j2` for `view` and formats the output through `gofmt`.
    pub fn render_spec(&self, view: &GoJsonRpcSpecView) -> IdlcResult<String> {
        let rendered = self.render_template("spec.go.j2", view)?;
        format_go_source(&rendered)
    }

    /// Renders a named Go JSON-RPC template with context `ctx`.
    pub fn render_template<S: Serialize>(&self, name: &str, ctx: &S) -> IdlcResult<String> {
        templates::render_template(&self.env, name, ctx)
    }
}
