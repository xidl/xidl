use serde_json::{Value, json};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::JsonRpcInterface;

use super::annotations::OpenRpcAnnotations;
use super::context::OpenRpcContext;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

impl OpenRpcContext {
    pub(super) fn collect_spec(&mut self, spec: &hir::Specification, module_path: &[String]) {
        for def in &spec.0 {
            self.collect_def(def, module_path);
        }
    }

    pub(super) fn collect_interface(&mut self, interface: &JsonRpcInterface) {
        for method in &interface.methods {
            self.methods.push(self.render_method(interface, method));
        }
    }

    fn collect_def(&mut self, def: &hir::Definition, module_path: &[String]) {
        match def {
            hir::Definition::ModuleDcl(module) => self.collect_module(module, module_path),
            hir::Definition::TypeDcl(type_dcl) => self.collect_type_dcl(type_dcl, module_path),
            hir::Definition::ConstrTypeDcl(constr) => self.collect_constr_type(constr, module_path),
            hir::Definition::ExceptDcl(except) => self.collect_exception(except, module_path),
            hir::Definition::InterfaceDcl(interface) => {
                self.collect_interface_types(interface, module_path);
            }
            _ => {}
        }
    }

    fn collect_exception(&mut self, except: &hir::ExceptDcl, module_path: &[String]) {
        let name = scoped_name(module_path, &except.ident);
        let deprecated = OpenRpcAnnotations::deprecated_info(&except.annotations);
        let schema = OpenRpcAnnotations::apply_doc_and_deprecation(
            self.schema_for_members(module_path, &except.member, &except.annotations),
            OpenRpcAnnotations::doc_text(&except.annotations),
            deprecated.as_ref(),
        );
        self.schemas.insert(name, schema);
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
                hir::Export::ExceptDcl(except) => self.collect_exception(except, &next_path),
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
            hir::TypeDcl::TypedefDcl(typedef) => self.collect_typedef(typedef, module_path),
            hir::TypeDcl::ConstrTypeDcl(constr) => {
                self.collect_constr_type(constr, module_path);
            }
            hir::TypeDcl::NativeDcl(native) => {
                let name = scoped_name(module_path, &native.decl.0);
                let deprecated = OpenRpcAnnotations::deprecated_info(&native.annotations);
                let schema = OpenRpcAnnotations::apply_doc_and_deprecation(
                    json!({}),
                    OpenRpcAnnotations::doc_text(&native.annotations),
                    deprecated.as_ref(),
                );
                self.schemas.insert(name, schema);
            }
        }
    }

    fn collect_typedef(&mut self, typedef: &hir::TypedefDcl, module_path: &[String]) {
        let constr_target = match &typedef.ty {
            hir::TypedefType::ConstrTypeDcl(constr) => {
                self.collect_constr_type(constr, module_path);
                Self::constr_scoped_name(constr, module_path)
            }
            hir::TypedefType::TypeSpec(_) => None,
        };
        let doc = OpenRpcAnnotations::doc_text(&typedef.annotations);
        let deprecated = OpenRpcAnnotations::deprecated_info(&typedef.annotations);

        for decl in &typedef.decl {
            let name = scoped_name(module_path, declarator_name(decl));
            if constr_target.as_deref() == Some(name.as_str()) {
                if matches!(decl, hir::Declarator::ArrayDeclarator(_))
                    && let Some(base) = self.schemas.get(&name).cloned()
                {
                    let wrapped = OpenRpcAnnotations::apply_doc_and_deprecation(
                        Self::apply_array_declarator(base, decl),
                        doc.clone(),
                        deprecated.as_ref(),
                    );
                    self.schemas.insert(name, wrapped);
                }
                continue;
            }
            let raw_schema = match &typedef.ty {
                hir::TypedefType::TypeSpec(ty) => self.schema_for_decl(module_path, ty, decl),
                hir::TypedefType::ConstrTypeDcl(constr) => {
                    let base = Self::schema_for_constr_type(constr, module_path);
                    Self::apply_array_declarator(base, decl)
                }
            };
            let schema = OpenRpcAnnotations::apply_doc_and_deprecation(
                raw_schema,
                doc.clone(),
                deprecated.as_ref(),
            );
            self.schemas.insert(name, schema);
        }
    }

    fn collect_constr_type(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
        if let hir::ConstrTypeDcl::UnionDef(def) = constr {
            for case in &def.case {
                if let hir::ElementSpecTy::ConstrTypeDcl(nested) = &case.element.ty {
                    self.collect_constr_type(nested, module_path);
                }
            }
        }
        let Some((name, schema)) = self.collected_schema(constr, module_path) else {
            return;
        };
        self.schemas.insert(name, schema);
    }

    fn collected_schema(
        &self,
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
    ) -> Option<(String, Value)> {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                let deprecated = OpenRpcAnnotations::deprecated_info(&def.annotations);
                Some((
                    scoped_name(module_path, &def.ident),
                    OpenRpcAnnotations::apply_doc_and_deprecation(
                        self.schema_for_struct_def(module_path, def),
                        OpenRpcAnnotations::doc_text(&def.annotations),
                        deprecated.as_ref(),
                    ),
                ))
            }
            hir::ConstrTypeDcl::EnumDcl(def) => {
                let values = def
                    .member
                    .iter()
                    .map(|value| {
                        Value::String(hir::effective_wire_name(
                            &value.ident,
                            &value.annotations,
                            &def.annotations,
                        ))
                    })
                    .collect::<Vec<_>>();
                let deprecated = OpenRpcAnnotations::deprecated_info(&def.annotations);
                Some((
                    scoped_name(module_path, &def.ident),
                    OpenRpcAnnotations::apply_doc_and_deprecation(
                        json!({ "type": "string", "enum": values }),
                        OpenRpcAnnotations::doc_text(&def.annotations),
                        deprecated.as_ref(),
                    ),
                ))
            }
            hir::ConstrTypeDcl::UnionDef(def) => {
                let deprecated = OpenRpcAnnotations::deprecated_info(&def.annotations);
                Some((
                    scoped_name(module_path, &def.ident),
                    OpenRpcAnnotations::apply_doc_and_deprecation(
                        self.schema_for_union(module_path, def),
                        OpenRpcAnnotations::doc_text(&def.annotations),
                        deprecated.as_ref(),
                    ),
                ))
            }
            hir::ConstrTypeDcl::BitsetDcl(def) => {
                let deprecated = OpenRpcAnnotations::deprecated_info(&def.annotations);
                Some((
                    scoped_name(module_path, &def.ident),
                    OpenRpcAnnotations::apply_doc_and_deprecation(
                        json!({ "type": "integer" }),
                        OpenRpcAnnotations::doc_text(&def.annotations),
                        deprecated.as_ref(),
                    ),
                ))
            }
            hir::ConstrTypeDcl::BitmaskDcl(def) => {
                let deprecated = OpenRpcAnnotations::deprecated_info(&def.annotations);
                Some((
                    scoped_name(module_path, &def.ident),
                    OpenRpcAnnotations::apply_doc_and_deprecation(
                        json!({ "type": "integer" }),
                        OpenRpcAnnotations::doc_text(&def.annotations),
                        deprecated.as_ref(),
                    ),
                ))
            }
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                None
            }
        }
    }

    fn constr_scoped_name(constr: &hir::ConstrTypeDcl, module_path: &[String]) -> Option<String> {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => &def.ident,
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionForwardDcl(def) => &def.ident,
        };
        Some(scoped_name(module_path, ident))
    }
}
