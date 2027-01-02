use std::collections::HashMap;

use crate::error::IdlcResult;
use crate::generate::typescript::definition::annotations::{ts_deprecation, ts_doc_lines};
use crate::generate::typescript::definition::contexts::{FieldTypeContext, TsType};
use crate::generate::typescript::definition::names::{indent_block, ts_ident, ts_prop_name};
use crate::generate::typescript::definition::type_expr::{
    apply_array_ts, ts_type_for_constr_inline,
};
use crate::generate::typescript::definition::union::TsUnion;
use crate::generate::utils::{declarator_name, doc_lines_from_annotations};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcHirDocument, JsonRpcInterface};

use super::context::{
    EnumBlockContext, ModuleBlockContext, RenderFlags, StructBlockContext, TypedefBlockContext,
    UnionBlockContext,
};
use super::exceptions::ExceptionCatalog;
use super::interface::{InterfaceBuilder, RootImportUsage};
use super::renderer::TypescriptJsonRpcRenderer;
use super::scope::TypeScope;

struct WalkState<'a> {
    interfaces: &'a [JsonRpcInterface],
    iface_cursor: usize,
    roots: RootImportUsage,
}

/// Renders data types, exceptions, modules, and JSON-RPC interfaces into TypeScript blocks.
pub(super) struct DefinitionBuilder<'a> {
    pub(super) renderer: &'a TypescriptJsonRpcRenderer,
    pub(super) scope: &'a TypeScope,
    pub(super) exceptions: &'a ExceptionCatalog,
    pub(super) flags: RenderFlags,
}

impl DefinitionBuilder<'_> {
    /// Renders all declarations in `doc` while tracking root namespace usage.
    pub(super) fn render_document(
        &self,
        doc: &JsonRpcHirDocument,
        roots: &mut RootImportUsage,
    ) -> IdlcResult<Vec<String>> {
        let mut state = WalkState {
            interfaces: &doc.interfaces,
            iface_cursor: 0,
            roots: RootImportUsage::default(),
        };
        let blocks = self.render_defs(&doc.spec.0, &[], &mut state)?;
        roots.type_import |= state.roots.type_import;
        roots.value_import |= state.roots.value_import;
        Ok(blocks)
    }

    fn render_defs(
        &self,
        defs: &[hir::Definition],
        module_path: &[String],
        state: &mut WalkState<'_>,
    ) -> IdlcResult<Vec<String>> {
        let mut out = Vec::new();
        let mut module_order = Vec::new();
        let mut module_blocks = HashMap::<String, Vec<String>>::new();
        let mut module_docs = HashMap::<String, Vec<String>>::new();

        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut next_path = module_path.to_vec();
                    next_path.push(module.ident.clone());
                    let nested = self.render_defs(&module.definition, &next_path, state)?;
                    if !nested.is_empty() {
                        let entry =
                            module_blocks
                                .entry(module.ident.clone())
                                .or_insert_with(|| {
                                    module_order.push(module.ident.clone());
                                    Vec::new()
                                });
                        entry.extend(nested);
                        let doc = ts_doc_lines(&module.annotations)?;
                        module_docs
                            .entry(module.ident.clone())
                            .and_modify(|existing| {
                                if existing.is_empty() {
                                    *existing = doc.clone();
                                }
                            })
                            .or_insert(doc);
                    }
                }
                hir::Definition::ConstrTypeDcl(constr) => {
                    out.extend(self.render_constr(constr, module_path, &mut state.roots)?);
                }
                hir::Definition::TypeDcl(ty) => {
                    out.extend(self.render_type_dcl(ty, module_path, &mut state.roots)?);
                }
                hir::Definition::ExceptDcl(except) => {
                    out.push(self.render_exception(except, module_path, &mut state.roots)?);
                }
                hir::Definition::InterfaceDcl(iface) => {
                    if let Some(rendered) = self.render_interface(iface, module_path, state)? {
                        out.push(rendered);
                    }
                }
                hir::Definition::ConstDcl(_)
                | hir::Definition::Pragma(_)
                | hir::Definition::AnnotationDcl(_) => {}
            }
        }

        for name in module_order {
            let blocks = module_blocks.remove(&name).unwrap_or_default();
            let doc = module_docs.remove(&name).unwrap_or_default();
            let body = blocks.join("\n\n");
            out.push(self.renderer.render_template(
                "module.ts.j2",
                &ModuleBlockContext {
                    ident: ts_ident(&name),
                    doc,
                    blocks: vec![indent_block(&body, 1)],
                },
            )?);
        }

        Ok(out)
    }

    fn render_interface(
        &self,
        iface: &hir::InterfaceDcl,
        module_path: &[String],
        state: &mut WalkState<'_>,
    ) -> IdlcResult<Option<String>> {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return Ok(None);
        };
        let matched = state
            .interfaces
            .get(state.iface_cursor)
            .filter(|item| item.ident == def.header.ident && item.module_path == module_path);
        let rpc_iface = if let Some(item) = matched {
            state.iface_cursor += 1;
            Some(item)
        } else {
            state
                .interfaces
                .iter()
                .find(|item| item.ident == def.header.ident && item.module_path == module_path)
        };
        let Some(rpc_iface) = rpc_iface else {
            return Ok(None);
        };

        let mut nested_blocks = Vec::new();
        if let Some(body) = &def.interface_body {
            let mut nested_scope = module_path.to_vec();
            nested_scope.push(def.header.ident.clone());
            for export in &body.0 {
                match export {
                    hir::Export::TypeDcl(ty) => {
                        for block in self.render_type_dcl(ty, &nested_scope, &mut state.roots)? {
                            nested_blocks.push(indent_block(&block, 1));
                        }
                    }
                    hir::Export::ExceptDcl(except) => {
                        let block =
                            self.render_exception(except, &nested_scope, &mut state.roots)?;
                        nested_blocks.push(indent_block(&block, 1));
                    }
                    _ => {}
                }
            }
        }

        let ctx = InterfaceBuilder {
            scope: self.scope,
            exceptions: self.exceptions,
            flags: self.flags,
        }
        .build(rpc_iface, nested_blocks, &mut state.roots)?;

        self.renderer
            .render_template("interface.ts.j2", &ctx)
            .map(Some)
    }

    fn render_exception(
        &self,
        except: &hir::ExceptDcl,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<String> {
        let ctx = ExceptionCatalog::build_context(
            except,
            self.scope,
            module_path,
            &mut roots.type_import,
        )?;
        self.renderer.render_template("exception.ts.j2", &ctx)
    }

    fn render_type_dcl(
        &self,
        ty: &hir::TypeDcl,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<Vec<String>> {
        match ty {
            hir::TypeDcl::ConstrTypeDcl(constr) => self.render_constr(constr, module_path, roots),
            hir::TypeDcl::TypedefDcl(typedef) => self.render_typedef(typedef, module_path, roots),
            hir::TypeDcl::NativeDcl(native) => {
                let rendered = self.renderer.render_template(
                    "typedef.ts.j2",
                    &TypedefBlockContext {
                        name: ts_ident(&native.decl.0),
                        type_expr: TsType::Any,
                        doc: doc_lines_from_annotations(&native.annotations),
                    },
                )?;
                Ok(vec![rendered])
            }
        }
    }

    fn render_typedef(
        &self,
        typedef: &hir::TypedefDcl,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<Vec<String>> {
        let mut out = Vec::new();
        for decl in &typedef.decl {
            let name = ts_ident(declarator_name(decl));
            let base = match &typedef.ty {
                hir::TypedefType::TypeSpec(spec) => {
                    self.scope
                        .ts_type(spec, module_path, &mut roots.type_import)
                }
                hir::TypedefType::ConstrTypeDcl(constr) => self.scope.normalize_ts_type(
                    ts_type_for_constr_inline(constr),
                    module_path,
                    &mut roots.type_import,
                ),
            };
            let type_expr = apply_array_ts(base, decl);
            out.push(self.renderer.render_template(
                "typedef.ts.j2",
                &TypedefBlockContext {
                    name,
                    type_expr,
                    doc: ts_doc_lines(&typedef.annotations)?,
                },
            )?);
        }
        Ok(out)
    }

    fn render_constr(
        &self,
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<Vec<String>> {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                Ok(vec![self.render_struct(def, module_path, roots)?])
            }
            hir::ConstrTypeDcl::EnumDcl(def) => Ok(vec![self.render_enum(def)?]),
            hir::ConstrTypeDcl::UnionDef(def) => {
                Ok(vec![self.render_union(def, module_path, roots)?])
            }
            hir::ConstrTypeDcl::BitsetDcl(def) => Ok(vec![self.render_bit_type(&def.ident)?]),
            hir::ConstrTypeDcl::BitmaskDcl(def) => Ok(vec![self.render_bit_type(&def.ident)?]),
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                Ok(Vec::new())
            }
        }
    }

    fn render_struct(
        &self,
        def: &hir::StructDcl,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<String> {
        let ident = ts_ident(&def.ident);
        let extends = if def.parent.is_empty() {
            None
        } else {
            Some(
                def.parent
                    .iter()
                    .map(|parent| {
                        TsType::ScopedName(self.scope.resolve_name(
                            parent,
                            module_path,
                            &mut roots.type_import,
                        ))
                    })
                    .collect(),
            )
        };
        let mut fields = Vec::new();
        for member in &def.member {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let doc = ts_doc_lines(&member.annotations)?;
            let optional = member.is_optional();
            for decl in &member.ident {
                let raw_name = declarator_name(decl);
                let wire_name =
                    hir::effective_wire_name(raw_name, &member.annotations, &def.annotations);
                let base_ty = self
                    .scope
                    .ts_type(&member.ty, module_path, &mut roots.type_import);
                fields.push(FieldTypeContext {
                    prop: ts_prop_name(&wire_name),
                    ty: apply_array_ts(base_ty, decl),
                    optional,
                    doc: doc.clone(),
                });
            }
        }
        self.renderer.render_template(
            "struct.ts.j2",
            &StructBlockContext {
                ident,
                extends,
                fields,
                doc: ts_doc_lines(&def.annotations)?,
            },
        )
    }

    fn render_enum(&self, def: &hir::EnumDcl) -> IdlcResult<String> {
        let mut doc = ts_doc_lines(&def.annotations)?;
        let mut members = Vec::with_capacity(def.member.len());
        for value in &def.member {
            let wire = hir::effective_wire_name(&value.ident, &value.annotations, &def.annotations);
            if let Some(info) = ts_deprecation(&value.annotations)? {
                doc.push(info.enumerator_note(&wire));
            }
            members.push(wire);
        }
        self.renderer.render_template(
            "enum.ts.j2",
            &EnumBlockContext {
                ident: ts_ident(&def.ident),
                members,
                doc,
            },
        )
    }

    fn render_union(
        &self,
        def: &hir::UnionDef,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> IdlcResult<String> {
        let variants = TsUnion { definition: def }
            .types()
            .into_iter()
            .map(|variant| {
                self.scope
                    .normalize_ts_type(variant, module_path, &mut roots.type_import)
            })
            .collect::<Vec<_>>();
        self.renderer.render_template(
            "union.ts.j2",
            &UnionBlockContext {
                ident: ts_ident(&def.ident),
                variants,
                doc: ts_doc_lines(&def.annotations)?,
            },
        )
    }

    fn render_bit_type(&self, ident: &str) -> IdlcResult<String> {
        self.renderer.render_template(
            "typedef.ts.j2",
            &TypedefBlockContext {
                name: ts_ident(ident),
                type_expr: TsType::Primitive("number".to_string()),
                doc: Vec::new(),
            },
        )
    }
}
