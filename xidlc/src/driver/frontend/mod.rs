//! Compiler frontend stages converting IDL source into typed AST, version maps, and projected IR.

mod hir_stage;
mod typed_ast_stage;

pub use hir_stage::{CompileUnitInput, HirGen};
pub use typed_ast_stage::TypedAstGen;

use crate::targets::{ENABLE_METADATA_PROPERTY, HIR_KIND_PROPERTY, Plugin};
use xidl_parser::hir::ParserProperties;

/// Dispatches property probes for built-in frontend and IR debug targets.
pub(crate) struct FrontendStage;

impl FrontendStage {
    /// Returns the stage properties for a frontend or IR target, or `None` for backend targets.
    pub(crate) fn properties(plugin: &Plugin) -> Option<ParserProperties> {
        match plugin {
            Plugin::Hir | Plugin::TypedAst | Plugin::VersionMap => Some(crate::macros::hashmap! {
                ENABLE_METADATA_PROPERTY => true
            }),
            Plugin::RestHir => Some(crate::macros::hashmap! {
                HIR_KIND_PROPERTY => "http"
            }),
            Plugin::JsonRpcHir => Some(crate::macros::hashmap! {
                HIR_KIND_PROPERTY => "jsonrpc"
            }),
            _ => None,
        }
    }
}
