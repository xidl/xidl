use std::collections::HashMap;

use serde_json::{Value, json};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcInterface, JsonRpcMethod};

use super::context::OpenRpcContext;

/// JSON-RPC 2.0 server error code emitted by generated xidl JSON-RPC exceptions.
const JSONRPC_SERVER_ERROR_CODE: i64 = -32000;

type MethodKey = (Vec<String>, String, String);

/// Index of per-operation and per-attribute `raises(...)` clauses across an IDL specification.
#[derive(Default)]
pub(super) struct OpenRpcExceptionCatalog {
    method_raises: HashMap<MethodKey, Vec<hir::ScopedName>>,
}

impl OpenRpcExceptionCatalog {
    pub(super) fn collect_spec(&mut self, spec: &hir::Specification) {
        self.collect_defs(&spec.0, &[]);
    }

    pub(super) fn render_errors(
        &self,
        ctx: &OpenRpcContext,
        interface: &JsonRpcInterface,
        method: &JsonRpcMethod,
    ) -> Vec<Value> {
        let key = (
            interface.module_path.clone(),
            interface.ident.clone(),
            method.name.clone(),
        );
        let Some(raised) = self.method_raises.get(&key) else {
            return Vec::new();
        };
        let mut scope = interface.module_path.clone();
        scope.push(interface.ident.clone());

        let mut seen = Vec::<String>::new();
        let mut out = Vec::new();
        for exc_name in raised {
            let resolved = ctx.resolve_scoped_name(&scope, exc_name);
            if seen.contains(&resolved) {
                continue;
            }
            seen.push(resolved.clone());
            let raw_ident = exc_name
                .name
                .last()
                .cloned()
                .unwrap_or_else(|| resolved.clone());
            out.push(json!({
                "code": JSONRPC_SERVER_ERROR_CODE,
                "message": raw_ident,
                "data": OpenRpcContext::schema_ref(&resolved),
            }));
        }
        out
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
                    self.insert_getter_raises(
                        module_path,
                        iface_name,
                        &declarator.0,
                        (&raises.0, is_stream),
                    );
                }
            }
            hir::AttrDclInner::AttrSpec(spec) => {
                if let hir::AttrDeclarator::WithRaises { declarator, raises } = &spec.declarator {
                    let setter = format!("set_attribute_{}", declarator.0);
                    match raises {
                        hir::AttrRaisesExpr::Case1(get_exc, set_exc) => {
                            if !get_exc.expr.0.is_empty() {
                                self.insert_getter_raises(
                                    module_path,
                                    iface_name,
                                    &declarator.0,
                                    (&get_exc.expr.0, is_stream),
                                );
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

    fn insert_getter_raises(
        &mut self,
        module_path: &[String],
        iface_name: &str,
        attr_name: &str,
        raises_and_stream: (&[hir::ScopedName], bool),
    ) {
        let (raises, is_stream) = raises_and_stream;
        let getter = format!("get_attribute_{attr_name}");
        self.method_raises.insert(
            (module_path.to_vec(), iface_name.to_string(), getter),
            raises.to_vec(),
        );
        if is_stream {
            let watch = format!("watch_attribute_{attr_name}");
            self.method_raises.insert(
                (module_path.to_vec(), iface_name.to_string(), watch),
                raises.to_vec(),
            );
        }
    }
}
