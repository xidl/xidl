use serde::Serialize;
use xidl_parser::hir;

use crate::error::IdlcResult;
use crate::generate::rust_jsonrpc::JsonRpcRenderer;
use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::scope::TypeIndex;
use crate::generate::utils::declarator_name;

#[derive(Serialize)]
struct ExceptionRpcContext {
    ident: String,
    raw_name: String,
    wire_names: Vec<String>,
    all_optional: bool,
    allow_deprecated: bool,
}

/// Renders JSON-RPC 2.0 error conversion and `std::error::Error` impls for IDL exceptions.
pub(crate) struct ExceptionRpcBuilder<'a> {
    renderer: &'a JsonRpcRenderer,
    index: &'a TypeIndex,
}

impl<'a> ExceptionRpcBuilder<'a> {
    /// Creates an exception helper renderer backed by `renderer` and `index`.
    pub(crate) fn new(renderer: &'a JsonRpcRenderer, index: &'a TypeIndex) -> Self {
        Self { renderer, index }
    }

    /// Renders JSON-RPC error encoding, decoding, and trait implementations for `def`.
    pub(crate) fn render(
        &self,
        def: &hir::ExceptDcl,
        module_path: &[String],
        parent_deprecated: bool,
    ) -> IdlcResult<String> {
        let mut wire_names = Vec::new();
        let mut all_optional = true;
        let mut refs_deprecated = false;

        for member in &def.member {
            if hir::is_skipped(&member.annotations)
                || hir::has_annotation(&member.annotations, "header")
                || hir::has_annotation(&member.annotations, "cookie")
            {
                continue;
            }
            refs_deprecated |= self
                .index
                .type_references_deprecated(module_path, &member.ty)
                || TypeIndex::has_deprecated(&member.annotations);
            let optional = member.is_optional();
            all_optional &= optional;
            for decl in &member.ident {
                let raw = declarator_name(decl);
                let wire = hir::effective_wire_name(raw, &member.annotations, &def.annotations);
                wire_names.push(wire);
            }
        }

        let allow_deprecated =
            parent_deprecated || refs_deprecated || TypeIndex::has_deprecated(&def.annotations);
        let raw_name = hir::field_rename(&def.annotations).unwrap_or_else(|| def.ident.clone());
        let ctx = ExceptionRpcContext {
            ident: RustIdent::escape(&def.ident),
            raw_name,
            wire_names,
            all_optional,
            allow_deprecated,
        };
        self.renderer.render_template("exception_rpc.rs.j2", &ctx)
    }
}
