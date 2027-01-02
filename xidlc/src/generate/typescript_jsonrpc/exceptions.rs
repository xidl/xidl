use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::typescript::definition::annotations::ts_doc_lines;
use crate::generate::typescript::definition::names::{ts_ident, ts_prop_name};
use crate::generate::typescript::definition::type_expr::apply_array_ts;
use crate::generate::utils::declarator_name;
use xidl_parser::hir;

use super::context::{ExceptionContext, ExceptionFieldContext};
use super::scope::TypeScope;

type MethodKey = (Vec<String>, String, String);

/// Index of IDL `exception` declarations and per-operation `raises(...)` clauses.
#[derive(Default)]
pub(super) struct ExceptionCatalog {
    method_raises: HashMap<MethodKey, Vec<hir::ScopedName>>,
}

impl ExceptionCatalog {
    /// Collects operation and attribute `raises(...)` clauses across `spec`.
    pub(super) fn from_spec(spec: &hir::Specification) -> Self {
        let mut catalog = Self::default();
        catalog.collect_defs(&spec.0, &[]);
        catalog
    }

    /// Resolves runtime `<Exception>.decodeErrorObject` references for a method.
    pub(super) fn decoders_for(
        &self,
        scope: &TypeScope,
        key: &MethodKey,
        root_value_used: &mut bool,
    ) -> Vec<String> {
        let Some(names) = self.method_raises.get(key) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for name in names {
            let resolved = scope.resolve_name(name, &key.0, root_value_used);
            let decoder = format!("{resolved}.decodeErrorObject");
            if !out.contains(&decoder) {
                out.push(decoder);
            }
        }
        out
    }

    /// Builds an [`ExceptionContext`] from an HIR `ExceptDcl`.
    pub(super) fn build_context(
        except: &hir::ExceptDcl,
        scope: &TypeScope,
        module_path: &[String],
        root_type_used: &mut bool,
    ) -> IdlcResult<ExceptionContext> {
        let mut fields = Vec::new();
        for member in &except.member {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let optional = member.is_optional();
            for decl in &member.ident {
                let raw_name = declarator_name(decl);
                let wire_name =
                    hir::effective_wire_name(raw_name, &member.annotations, &except.annotations);
                let ident = ts_ident(raw_name);
                let base_ty = scope.ts_type(&member.ty, module_path, root_type_used);
                let ty = apply_array_ts(base_ty, decl);
                let conflicts_with_error = matches!(
                    ident.as_str(),
                    "name" | "message" | "stack" | "cause" | "code" | "data"
                );
                fields.push(ExceptionFieldContext {
                    ident,
                    prop: ts_prop_name(&wire_name),
                    wire_name,
                    ty,
                    optional,
                    conflicts_with_error,
                });
            }
        }
        let all_optional = fields.iter().all(|field| field.optional);
        Ok(ExceptionContext {
            ident: ts_ident(&except.ident),
            raw_name: except.ident.clone(),
            doc: ts_doc_lines(&except.annotations)?,
            fields,
            all_optional,
        })
    }

    fn collect_defs(&mut self, defs: &[hir::Definition], module_path: &[String]) {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut next = module_path.to_vec();
                    next.push(module.ident.clone());
                    self.collect_defs(&module.definition, &next);
                }
                hir::Definition::InterfaceDcl(iface) => {
                    self.collect_interface(iface, module_path);
                }
                _ => {}
            }
        }
    }

    fn collect_interface(&mut self, iface: &hir::InterfaceDcl, module_path: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return;
        };
        let Some(body) = &def.interface_body else {
            return;
        };
        let iface_name = &def.header.ident;
        for export in &body.0 {
            match export {
                hir::Export::OpDcl(op) => {
                    if let Some(raises) = &op.raises
                        && !raises.0.is_empty()
                    {
                        self.method_raises.insert(
                            (module_path.to_vec(), iface_name.clone(), op.ident.clone()),
                            raises.0.clone(),
                        );
                    }
                }
                hir::Export::AttrDcl(attr) => {
                    self.collect_attr_raises(attr, module_path, iface_name);
                }
                _ => {}
            }
        }
    }

    fn collect_attr_raises(
        &mut self,
        attr: &hir::AttrDcl,
        module_path: &[String],
        iface_name: &str,
    ) {
        let is_stream = hir::has_annotation(&attr.annotations, "server_stream");
        match &attr.decl {
            hir::AttrDclInner::ReadonlyAttrSpec(spec) => {
                if let hir::ReadonlyAttrDeclarator::WithRaises { declarator, raises } =
                    &spec.declarator
                    && !raises.0.is_empty()
                {
                    let getter = format!("get_attribute_{}", declarator.0);
                    self.method_raises.insert(
                        (module_path.to_vec(), iface_name.to_string(), getter),
                        raises.0.clone(),
                    );
                    if is_stream {
                        let watch = format!("watch_attribute_{}", declarator.0);
                        self.method_raises.insert(
                            (module_path.to_vec(), iface_name.to_string(), watch),
                            raises.0.clone(),
                        );
                    }
                }
            }
            hir::AttrDclInner::AttrSpec(spec) => {
                if let hir::AttrDeclarator::WithRaises { declarator, raises } = &spec.declarator {
                    let getter = format!("get_attribute_{}", declarator.0);
                    let setter = format!("set_attribute_{}", declarator.0);
                    match raises {
                        hir::AttrRaisesExpr::Case1(get_exc, set_exc) => {
                            if !get_exc.expr.0.is_empty() {
                                self.method_raises.insert(
                                    (module_path.to_vec(), iface_name.to_string(), getter),
                                    get_exc.expr.0.clone(),
                                );
                                if is_stream {
                                    let watch = format!("watch_attribute_{}", declarator.0);
                                    self.method_raises.insert(
                                        (module_path.to_vec(), iface_name.to_string(), watch),
                                        get_exc.expr.0.clone(),
                                    );
                                }
                            }
                            if let Some(set_exc) = set_exc
                                && !set_exc.expr.0.is_empty()
                            {
                                self.method_raises.insert(
                                    (module_path.to_vec(), iface_name.to_string(), setter),
                                    set_exc.expr.0.clone(),
                                );
                            }
                        }
                        hir::AttrRaisesExpr::SetExcepExpr(set_exc) => {
                            if !set_exc.expr.0.is_empty() {
                                self.method_raises.insert(
                                    (module_path.to_vec(), iface_name.to_string(), setter),
                                    set_exc.expr.0.clone(),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
