use crate::error::{IdlcError, IdlcResult};
use include_dir::Dir;
use minijinja::{Environment, Error, ErrorKind};
use serde::Serialize;

/// Loads a UTF-8 template source from an embedded directory.
pub(crate) fn load_template(dir: &Dir<'_>, name: &str) -> Result<String, Error> {
    let file = dir.get_file(name).ok_or_else(|| {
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

/// Builds a MiniJinja environment backed by `dir`.
pub(crate) fn new_environment(dir: &'static Dir<'static>) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_loader(move |name| load_template(dir, name).map(Some));
    env
}

/// Renders `template` in `env` with serialization context `ctx`.
pub(crate) fn render_template<T: Serialize>(
    env: &Environment<'_>,
    template: &str,
    ctx: &T,
) -> IdlcResult<String> {
    env.get_template(template)
        .map_err(|err| IdlcError::template(format!("template '{template}': {err}")))?
        .render(ctx)
        .map_err(|err| IdlcError::template(format!("template '{template}': {err}")))
}
