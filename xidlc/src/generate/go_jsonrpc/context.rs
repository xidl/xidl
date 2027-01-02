//! Semantic scope, package import, and IDL exception resolution for `go-jsonrpc`.

use std::collections::{BTreeMap, BTreeSet};

use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

use super::model::ExceptionView;
use crate::generate::go::{GoImport, GoNames, GoPackages, GoScope};
use crate::generate::utils::declarator_name;
use crate::generate::utils::scope::resolve_canonical;

/// Canonical `(module_path, interface_ident, method_name)` lookup key for `raises(...)`.
pub(crate) type MethodLookupKey = (Vec<String>, String, String);

#[derive(Clone, Default)]
struct ExceptionShape {
    required_fields: Vec<String>,
    all_fields: Vec<String>,
}

/// Shared symbol, import, and exception index for rendering a JSON-RPC unit into Go.
pub(crate) struct GoJsonRpcContext {
    names: GoNames,
    packages: GoPackages,
    local_exceptions: BTreeMap<String, ExceptionShape>,
    raises_by_method: BTreeMap<MethodLookupKey, Vec<hir::ScopedName>>,
}

impl GoJsonRpcContext {
    /// Indexes declarations, imports, and `raises(...)` clauses from `doc` and `properties`.
    pub(crate) fn new(doc: &JsonRpcHirDocument, properties: &ParserProperties) -> Self {
        let mut ctx = Self {
            names: GoNames::collect(&doc.spec),
            packages: GoPackages::of(properties),
            local_exceptions: BTreeMap::new(),
            raises_by_method: BTreeMap::new(),
        };
        ctx.index_definitions(&doc.spec.0, &[]);
        ctx
    }

    /// Creates a lexical [`GoScope`] at declaration `path`.
    pub(crate) fn scope<'a>(&'a self, path: &'a [String]) -> GoScope<'a> {
        GoScope::new(&self.names, &self.packages, path)
    }

    /// Returns all external Go imports referenced during type resolution.
    pub(crate) fn imports(&self) -> Vec<GoImport> {
        self.packages.imports()
    }

    /// Resolves `raises(...)` exceptions for an operation or attribute accessor.
    pub(crate) fn resolve_exceptions(&self, key: &MethodLookupKey) -> Vec<ExceptionView> {
        let Some(raised) = self.raises_by_method.get(key) else {
            return Vec::new();
        };
        let (module_path, interface_ident, _) = key;
        let mut iface_scope = module_path.clone();
        iface_scope.push(interface_ident.clone());
        let scope = self.scope(&iface_scope);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for target in raised {
            let go_type = scope.reference(target);
            if !seen.insert(go_type.clone()) {
                continue;
            }
            let canonical = resolve_canonical(&iface_scope, target, |candidate| {
                self.local_exceptions.contains_key(candidate)
            });
            let shape = canonical
                .as_deref()
                .and_then(|c| self.local_exceptions.get(c))
                .cloned()
                .unwrap_or_default();
            let wire_name = canonical
                .map(|c| c.replace("::", "."))
                .unwrap_or_else(|| target.name.join("."));
            let short_name = target
                .name
                .last()
                .cloned()
                .unwrap_or_else(|| go_type.clone());
            out.push(ExceptionView {
                go_type,
                wire_name,
                short_name,
                required_fields: shape.required_fields,
                all_fields: shape.all_fields,
            });
        }
        out
    }

    fn index_definitions(&mut self, defs: &[hir::Definition], module_path: &[String]) {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = module_path.to_vec();
                    nested.push(module.ident.clone());
                    self.index_definitions(&module.definition, &nested);
                }
                hir::Definition::ExceptDcl(except) => {
                    self.insert_exception(module_path, except);
                }
                hir::Definition::InterfaceDcl(interface) => {
                    self.index_interface(interface, module_path);
                }
                _ => {}
            }
        }
    }

    fn index_interface(&mut self, interface: &hir::InterfaceDcl, module_path: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return;
        };
        let Some(body) = &def.interface_body else {
            return;
        };
        let iface_ident = &def.header.ident;
        let mut iface_scope = module_path.to_vec();
        iface_scope.push(iface_ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::ExceptDcl(except) => {
                    self.insert_exception(&iface_scope, except);
                }
                hir::Export::OpDcl(op) => {
                    if let Some(raises) = &op.raises {
                        let key = (module_path.to_vec(), iface_ident.clone(), op.ident.clone());
                        self.insert_raises(key, &raises.0);
                    }
                }
                hir::Export::AttrDcl(attr) => {
                    self.index_attr_raises(module_path, iface_ident, attr);
                }
                _ => {}
            }
        }
    }

    fn index_attr_raises(&mut self, module_path: &[String], iface: &str, attr: &hir::AttrDcl) {
        let is_stream = hir::has_annotation(&attr.annotations, "server_stream");
        match &attr.decl {
            hir::AttrDclInner::ReadonlyAttrSpec(spec) => {
                if let Some(raises) = spec.declarator.raises() {
                    for decl in spec.declarator.declarators() {
                        let key = (
                            module_path.to_vec(),
                            iface.to_string(),
                            format!("get_attribute_{}", decl.0),
                        );
                        self.insert_raises(key, &raises.0);
                        if is_stream {
                            let watch_key = (
                                module_path.to_vec(),
                                iface.to_string(),
                                format!("watch_attribute_{}", decl.0),
                            );
                            self.insert_raises(watch_key, &raises.0);
                        }
                    }
                }
            }
            hir::AttrDclInner::AttrSpec(spec) => {
                let hir::AttrDeclarator::WithRaises { declarator, raises } = &spec.declarator
                else {
                    return;
                };
                let get_key = (
                    module_path.to_vec(),
                    iface.to_string(),
                    format!("get_attribute_{}", declarator.0),
                );
                let set_key = (
                    module_path.to_vec(),
                    iface.to_string(),
                    format!("set_attribute_{}", declarator.0),
                );
                match raises {
                    hir::AttrRaisesExpr::Case1(get_ex, set_ex) => {
                        self.insert_raises(get_key, &get_ex.expr.0);
                        if is_stream {
                            let watch_key = (
                                module_path.to_vec(),
                                iface.to_string(),
                                format!("watch_attribute_{}", declarator.0),
                            );
                            self.insert_raises(watch_key, &get_ex.expr.0);
                        }
                        if let Some(set_ex) = set_ex {
                            self.insert_raises(set_key, &set_ex.expr.0);
                        }
                    }
                    hir::AttrRaisesExpr::SetExcepExpr(set_ex) => {
                        self.insert_raises(set_key, &set_ex.expr.0);
                    }
                }
            }
        }
    }

    fn insert_exception(&mut self, scope: &[String], except: &hir::ExceptDcl) {
        let mut shape = ExceptionShape::default();
        for member in &except.member {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let optional = member.is_optional();
            for decl in &member.ident {
                let raw_name = declarator_name(decl);
                let wire_name =
                    hir::effective_wire_name(raw_name, &member.annotations, &except.annotations);
                shape.all_fields.push(wire_name.clone());
                if !optional {
                    shape.required_fields.push(wire_name);
                }
            }
        }
        let key = if scope.is_empty() {
            except.ident.clone()
        } else {
            format!("{}::{}", scope.join("::"), except.ident)
        };
        self.local_exceptions.insert(key, shape);
    }

    fn insert_raises(&mut self, key: MethodLookupKey, raises: &[hir::ScopedName]) {
        if !raises.is_empty() {
            self.raises_by_method.insert(key, raises.to_vec());
        }
    }
}
