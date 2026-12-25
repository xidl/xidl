use crate::error::IdlcResult;
use crate::generate::rust::util::{
    rust_deprecated_attr, rust_derive_info_with_extra, rust_passthrough_attrs_from_annotations,
};
use crate::generate::rust::{RustRender, RustRenderOutput, RustRenderScope, RustRenderer};
use crate::generate::utils::{declarator_name, doc_lines_from_annotations};
use serde_json::json;
use xidl_parser::hir::{self, has_annotation};

impl RustRender for hir::ExceptDcl {
    fn render(&self, renderer: &RustRenderer) -> IdlcResult<RustRenderOutput> {
        renderer.render_exception(self, RustRenderScope::default_in(&[]))
    }
}

impl RustRenderer {
    /// Renders an exception declaration using `scope` for module and name resolution.
    pub(crate) fn render_exception(
        &self,
        def: &hir::ExceptDcl,
        scope: RustRenderScope<'_>,
    ) -> IdlcResult<RustRenderOutput> {
        // Like structs: the whole exception silences the lint when its
        // members reach deprecated declarations, so field type paths and
        // derive expansions stay quiet while consumers stay warned.
        let allow_deprecated = self
            .deprecated()
            .exception_references_deprecated(scope.module_path, def)
            || rust_deprecated_attr(&[&def.annotations])?.is_some();
        let deprecated = def
            .member
            .iter()
            .map(|member| rust_deprecated_attr(&[&member.annotations]))
            .collect::<IdlcResult<Vec<_>>>()?;
        let members = def
            .member
            .iter()
            .zip(deprecated)
            .flat_map(|(member, deprecated)| {
                let doc = doc_lines_from_annotations(&member.annotations);
                let mut rust_attrs = rust_passthrough_attrs_from_annotations(&member.annotations);
                rust_attrs.extend(deprecated);
                // `@header`/`@cookie` members travel outside the body, so the
                // serialized error body excludes them; generated client/server
                // code moves the values through real headers instead.
                let skip = hir::is_skipped(&member.annotations)
                    || has_annotation(&member.annotations, "header")
                    || has_annotation(&member.annotations, "cookie");
                member.ident.iter().map(move |decl| {
                    let raw_name = declarator_name(decl);
                    let name = crate::generate::rust::util::rust_ident(raw_name);
                    let mut ty = self.declared_type_in_scope(&member.ty, decl, scope)?;
                    let optional = member.is_optional();
                    if optional {
                        ty = format!("Option<{ty}>");
                    }
                    let wire_name =
                        hir::effective_wire_name(raw_name, &member.annotations, &def.annotations);
                    let rename = (wire_name != raw_name).then_some(wire_name);
                    Ok(json!({
                        "ty": ty,
                        "name": name,
                        "serde_skip": skip,
                        "optional": optional,
                        "serde_rename": rename,
                        "doc": doc,
                        "rust_attrs": rust_attrs,
                    }))
                })
            })
            .collect::<IdlcResult<Vec<_>>>()?;
        let derive = rust_derive_info_with_extra(&def.annotations, &def.annotations);
        let mut rust_attrs = rust_passthrough_attrs_from_annotations(&def.annotations);
        if allow_deprecated {
            rust_attrs.push("allow(deprecated)".to_string());
        }
        rust_attrs.extend(rust_deprecated_attr(&[&def.annotations])?);
        let ctx = self.enrich_ctx(
            self.with_ident(
                json!({
                    "members": members,
                    "derive": derive.all,
                    "enable_serde_attrs": derive.enable_serde_attrs(),
                    "rust_attrs": rust_attrs,
                }),
                &def.ident,
            ),
            &doc_lines_from_annotations(&def.annotations),
        );
        self.render_source_template("exception.rs.j2", &ctx)
    }
}
