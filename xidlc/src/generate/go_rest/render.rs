use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::templates;
use include_dir::{Dir, include_dir};
use minijinja::Environment;
use serde::Serialize;
use std::process::{Command, Stdio};

use super::GoRestRenderOutput;

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/generate/go_rest/templates");

/// MiniJinja template renderer for Go REST client and server code.
pub struct GoRestRenderer {
    env: Environment<'static>,
}

impl GoRestRenderer {
    /// Creates a new Go REST renderer backed by embedded templates.
    pub fn new() -> IdlcResult<Self> {
        let env = templates::new_environment(&TEMPLATES);
        Ok(Self { env })
    }

    pub(crate) fn render_doc(&self, doc: Option<&str>) -> IdlcResult<String> {
        let Some(text) = doc else {
            return Ok(String::new());
        };
        self.render_template(
            "doc.go.j2",
            &minijinja::context! { lines => text.lines().collect::<Vec<_>>() },
        )
    }

    pub(crate) fn render_spec(&self, output: &GoRestRenderOutput) -> IdlcResult<String> {
        let rendered = self.render_template("spec.go.j2", output)?;
        format_go_source(&rendered)
    }

    /// Renders a named Go REST template with context `ctx`.
    pub fn render_template<S: Serialize>(&self, name: &str, ctx: &S) -> IdlcResult<String> {
        templates::render_template(&self.env, name, ctx)
    }
}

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
