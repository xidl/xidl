use crate::error::IdlcResult;

pub use crate::generate::typescript::renderer::TypescriptRenderer;

/// Model and schema files emitted by the TypeScript target.
#[derive(Default)]
pub struct TypescriptRenderOutput {
    /// TypeScript declaration file content.
    pub types: String,
    /// Zod schema file content.
    pub zod: String,
}

/// Renders a specification into the TypeScript model target.
pub trait TypescriptRender {
    /// Renders the specification's models and schemas.
    fn render(
        &self,
        file_stem: &str,
        renderer: &TypescriptRenderer,
    ) -> IdlcResult<TypescriptRenderOutput>;
}
