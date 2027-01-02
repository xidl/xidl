use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;
use std::process::{Command, Stdio};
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

/// Formats rendered Go `source` via `gofmt`, falling back to `source` if unavailable.
pub(crate) fn format_go_source(source: &str) -> IdlcResult<String> {
    let Ok(mut child) = Command::new("gofmt")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return Ok(source.to_string());
    };

    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin
            .write_all(source.as_bytes())
            .map_err(|err| IdlcError::template(format!("write gofmt stdin: {err}")))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|err| IdlcError::template(format!("wait for gofmt: {err}")))?;
    if output.status.success() {
        String::from_utf8(output.stdout)
            .map_err(|err| IdlcError::template(format!("decode gofmt output: {err}")))
    } else {
        Err(IdlcError::template(format!(
            "gofmt failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}
