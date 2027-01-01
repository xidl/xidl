use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcHirDocument, JsonRpcInterface};

use super::annotations::doc_text;
use super::schema::apply_schema_description;
use crate::generate::utils::scope::resolve_canonical;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

#[derive(Default)]
pub(super) struct OpenRpcContext {
    pub(super) schemas: BTreeMap<String, Value>,
    pub(super) methods: Vec<Value>,
    pub(super) info_title: Option<String>,
    pub(super) info_version: Option<String>,
    known_types: BTreeSet<String>,
}

impl OpenRpcContext {
    pub(super) fn collect_doc(&mut self, doc: &JsonRpcHirDocument) {
        self.info_title = doc
            .document
            .package
            .clone()
            .filter(|value| !value.is_empty());
        self.info_version = doc
            .document
            .version
            .clone()
            .filter(|value| !value.is_empty());
        self.index_spec(&doc.spec, &[]);
        self.collect_spec(&doc.spec, &[]);
        for interface in &doc.interfaces {
            self.collect_interface(interface);
        }
    }

    pub(super) fn resolve_scoped_name(
        &self,
        module_path: &[String],
        name: &hir::ScopedName,
    ) -> String {
        resolve_canonical(module_path, name, |candidate| {
            self.known_types.contains(candidate)
        })
        .map(|canonical| canonical.replace("::", "."))
        .unwrap_or_else(|| name.name.join("."))
    }

    fn canonical_key(module_path: &[String], ident: &str) -> String {
        if module_path.is_empty() {
            ident.to_string()
        } else {
            format!("{}::{ident}", module_path.join("::"))
        }
    }

    fn index_spec(&mut self, spec: &hir::Specification, module_path: &[String]) {
        for def in &spec.0 {
            self.index_def(def, module_path);
        }
    }

    fn index_def(&mut self, def: &hir::Definition, module_path: &[String]) {
        match def {
            hir::Definition::ModuleDcl(module) => {
                let mut next_path = module_path.to_vec();
                next_path.push(module.ident.clone());
                for nested in &module.definition {
                    self.index_def(nested, &next_path);
                }
            }
            hir::Definition::TypeDcl(type_dcl) => self.index_type_dcl(type_dcl, module_path),
            hir::Definition::ConstrTypeDcl(constr) => self.index_constr_type(constr, module_path),
            hir::Definition::ExceptDcl(except) => {
                self.known_types
                    .insert(Self::canonical_key(module_path, &except.ident));
            }
            hir::Definition::InterfaceDcl(interface) => {
                self.index_interface_types(interface, module_path);
            }
            _ => {}
        }
    }

    fn index_interface_types(&mut self, interface: &hir::InterfaceDcl, module_path: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return;
        };
        let Some(body) = &def.interface_body else {
            return;
        };
        let mut next_path = module_path.to_vec();
        next_path.push(def.header.ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(type_dcl) => self.index_type_dcl(type_dcl, &next_path),
                hir::Export::ExceptDcl(except) => {
                    self.known_types
                        .insert(Self::canonical_key(&next_path, &except.ident));
                }
                _ => {}
            }
        }
    }

    fn index_type_dcl(&mut self, type_dcl: &hir::TypeDcl, module_path: &[String]) {
        match type_dcl {
            hir::TypeDcl::TypedefDcl(typedef) => {
                if let hir::TypedefType::ConstrTypeDcl(constr) = &typedef.ty {
                    self.index_constr_type(constr, module_path);
                }
                for decl in &typedef.decl {
                    self.known_types
                        .insert(Self::canonical_key(module_path, declarator_name(decl)));
                }
            }
            hir::TypeDcl::ConstrTypeDcl(constr) => self.index_constr_type(constr, module_path),
            hir::TypeDcl::NativeDcl(_) => {}
        }
    }

    fn index_constr_type(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => &def.ident,
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return;
            }
        };
        self.known_types
            .insert(Self::canonical_key(module_path, ident));
    }

    fn collect_spec(&mut self, spec: &hir::Specification, module_path: &[String]) {
        for def in &spec.0 {
            self.collect_def(def, module_path);
        }
    }

    fn collect_def(&mut self, def: &hir::Definition, module_path: &[String]) {
        match def {
            hir::Definition::ModuleDcl(module) => self.collect_module(module, module_path),
            hir::Definition::TypeDcl(type_dcl) => self.collect_type_dcl(type_dcl, module_path),
            hir::Definition::ConstrTypeDcl(constr) => self.collect_constr_type(constr, module_path),
            hir::Definition::ExceptDcl(except) => {
                let name = scoped_name(module_path, &except.ident);
                let schema = self.schema_for_struct(module_path, &except.member);
                self.schemas.insert(name, schema);
            }
            hir::Definition::InterfaceDcl(interface) => {
                self.collect_interface_types(interface, module_path);
            }
            _ => {}
        }
    }

    fn collect_interface_types(&mut self, interface: &hir::InterfaceDcl, module_path: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return;
        };
        let Some(body) = &def.interface_body else {
            return;
        };
        let mut next_path = module_path.to_vec();
        next_path.push(def.header.ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(type_dcl) => self.collect_type_dcl(type_dcl, &next_path),
                hir::Export::ExceptDcl(except) => {
                    let name = scoped_name(&next_path, &except.ident);
                    let schema = self.schema_for_struct(&next_path, &except.member);
                    self.schemas.insert(name, schema);
                }
                _ => {}
            }
        }
    }

    fn collect_module(&mut self, module: &hir::ModuleDcl, module_path: &[String]) {
        let mut next_path = module_path.to_vec();
        next_path.push(module.ident.clone());
        for nested in &module.definition {
            self.collect_def(nested, &next_path);
        }
    }

    fn collect_type_dcl(&mut self, type_dcl: &hir::TypeDcl, module_path: &[String]) {
        match type_dcl {
            hir::TypeDcl::TypedefDcl(typedef) => {
                for decl in &typedef.decl {
                    let name = scoped_name(module_path, declarator_name(decl));
                    let schema = match &typedef.ty {
                        hir::TypedefType::TypeSpec(ty) => {
                            self.schema_for_decl(module_path, ty, decl)
                        }
                        hir::TypedefType::ConstrTypeDcl(constr) => {
                            self.collect_constr_type(constr, module_path);
                            Self::schema_for_constr_type(constr, module_path)
                        }
                    };
                    self.schemas.insert(name, schema);
                }
            }
            hir::TypeDcl::ConstrTypeDcl(constr) => {
                self.collect_constr_type(constr, module_path);
            }
            hir::TypeDcl::NativeDcl(_) => {}
        }
    }

    fn collect_constr_type(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
        let Some((name, schema)) = self.collected_schema(constr, module_path) else {
            return;
        };
        self.schemas.insert(name, schema);
    }

    fn collect_interface(&mut self, interface: &JsonRpcInterface) {
        let mut scope = interface.module_path.clone();
        scope.push(interface.ident.clone());
        for method in &interface.methods {
            self.methods.push(self.render_method(&scope, method));
        }
    }

    fn collected_schema(
        &self,
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
    ) -> Option<(String, Value)> {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => Some((
                scoped_name(module_path, &def.ident),
                apply_schema_description(
                    self.schema_for_struct(
                        module_path,
                        &def.members().cloned().collect::<Vec<_>>(),
                    ),
                    doc_text(&def.annotations),
                ),
            )),
            hir::ConstrTypeDcl::EnumDcl(def) => {
                let values = def
                    .member
                    .iter()
                    .map(|value| Value::String(value.ident.clone()))
                    .collect::<Vec<_>>();
                Some((
                    scoped_name(module_path, &def.ident),
                    apply_schema_description(
                        serde_json::json!({ "type": "string", "enum": values }),
                        doc_text(&def.annotations),
                    ),
                ))
            }
            hir::ConstrTypeDcl::UnionDef(def) => Some((
                scoped_name(module_path, &def.ident),
                apply_schema_description(
                    self.schema_for_union(module_path, def),
                    doc_text(&def.annotations),
                ),
            )),
            hir::ConstrTypeDcl::BitsetDcl(def) => Some((
                scoped_name(module_path, &def.ident),
                apply_schema_description(
                    serde_json::json!({ "type": "integer" }),
                    doc_text(&def.annotations),
                ),
            )),
            hir::ConstrTypeDcl::BitmaskDcl(def) => Some((
                scoped_name(module_path, &def.ident),
                apply_schema_description(
                    serde_json::json!({ "type": "integer" }),
                    doc_text(&def.annotations),
                ),
            )),
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                None
            }
        }
    }
}
