pub(crate) mod annotations;
pub(crate) mod contexts;
mod file_bindings;
mod module_render;
pub(crate) mod names;
mod output;
mod struct_fields;
pub(crate) mod type_expr;
mod type_render;
mod type_render_helpers;
mod type_target;
mod union;

#[cfg(test)]
mod tests;

pub(crate) use module_render::render_typescript;
pub(crate) use type_target::TypeRefTarget;
