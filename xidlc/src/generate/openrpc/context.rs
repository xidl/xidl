use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

use super::exceptions::OpenRpcExceptionCatalog;
use crate::generate::utils::scope::resolve_canonical;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

#[derive(Clone)]
pub(super) struct ScopedStruct {
    pub(super) module_path: Vec<String>,
    pub(super) def: hir::StructDcl,
}

#[derive(Default)]
pub(super) struct OpenRpcContext {
    pub(super) schemas: BTreeMap<String, Value>,
    pub(super) methods: Vec<Value>,
    pub(super) info_title: Option<String>,
    pub(super) info_version: Option<String>,
    pub(super) exceptions: OpenRpcExceptionCatalog,
    known_types: BTreeSet<String>,
    forward_types: BTreeSet<String>,
    local_structs: BTreeMap<String, ScopedStruct>,
    module_annotations: BTreeMap<Vec<String>, Vec<hir::Annotation>>,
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
        self.exceptions.collect_spec(&doc.spec);
        self.index_spec(&doc.spec, &[]);
        self.collect_spec(&doc.spec, &[]);
        for forward in &self.forward_types {
            self.schemas
                .entry(forward.clone())
                .or_insert_with(|| json!({ "type": "object" }));
        }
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

    pub(super) fn lookup_local_struct(
        &self,
        module_path: &[String],
        name: &hir::ScopedName,
    ) -> Option<(String, &ScopedStruct)> {
        let canonical = resolve_canonical(module_path, name, |candidate| {
            self.known_types.contains(candidate)
        })?;
        let entry = self.local_structs.get(&canonical)?;
        Some((canonical, entry))
    }

    pub(super) fn enclosing_module_annotations(
        &self,
        module_path: &[String],
    ) -> Vec<&[hir::Annotation]> {
        let mut out = Vec::new();
        for len in (1..=module_path.len()).rev() {
            if let Some(annotations) = self.module_annotations.get(&module_path[..len]) {
                out.push(annotations.as_slice());
            }
        }
        out
    }

    pub(super) fn canonical_key(module_path: &[String], ident: &str) -> String {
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
                self.module_annotations
                    .entry(next_path.clone())
                    .or_default()
                    .extend(module.annotations.iter().cloned());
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
            hir::TypeDcl::NativeDcl(native) => {
                self.known_types
                    .insert(Self::canonical_key(module_path, &native.decl.0));
            }
        }
    }

    fn index_constr_type(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                let key = Self::canonical_key(module_path, &def.ident);
                self.local_structs.insert(
                    key,
                    ScopedStruct {
                        module_path: module_path.to_vec(),
                        def: def.clone(),
                    },
                );
                &def.ident
            }
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => {
                for case in &def.case {
                    if let hir::ElementSpecTy::ConstrTypeDcl(nested) = &case.element.ty {
                        self.index_constr_type(nested, module_path);
                    }
                }
                &def.ident
            }
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(def) => {
                self.known_types
                    .insert(Self::canonical_key(module_path, &def.ident));
                self.forward_types
                    .insert(scoped_name(module_path, &def.ident));
                return;
            }
            hir::ConstrTypeDcl::UnionForwardDcl(def) => {
                self.known_types
                    .insert(Self::canonical_key(module_path, &def.ident));
                self.forward_types
                    .insert(scoped_name(module_path, &def.ident));
                return;
            }
        };
        self.known_types
            .insert(Self::canonical_key(module_path, ident));
    }
}
