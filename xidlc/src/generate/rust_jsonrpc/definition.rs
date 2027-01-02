use std::collections::{HashMap, HashSet};

use crate::error::IdlcResult;
use crate::generate::rust::util::rust_deprecated_attr;
use crate::generate::rust::{RustRenderScope, RustRenderer};
use crate::generate::rust_jsonrpc::JsonRpcRenderer;
use crate::generate::rust_jsonrpc::exceptions::ExceptionRpcBuilder;
use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::interface::InterfaceBuilder;
use crate::generate::rust_jsonrpc::scope::{JsonRpcTypeScope, TypeIndex};
use serde::Serialize;
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcHirDocument, JsonRpcInterface};

#[derive(Serialize)]
struct ModuleRenderContext<'a> {
    ident: String,
    attrs: &'a [String],
    definitions: &'a [String],
}

struct ScopeWalk<'a> {
    interfaces: &'a [JsonRpcInterface],
    cursor: usize,
    rendered_indices: HashSet<usize>,
}

impl<'a> ScopeWalk<'a> {
    fn new(interfaces: &'a [JsonRpcInterface]) -> Self {
        Self {
            interfaces,
            cursor: 0,
            rendered_indices: HashSet::new(),
        }
    }

    fn match_interface(
        &mut self,
        iface: &hir::InterfaceDcl,
        module_path: &[String],
    ) -> Option<&'a JsonRpcInterface> {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return None;
        };
        if let Some(candidate) = self
            .interfaces
            .get(self.cursor)
            .filter(|item| item.ident == def.header.ident && item.module_path == module_path)
        {
            self.rendered_indices.insert(self.cursor);
            self.cursor += 1;
            return Some(candidate);
        }
        for (idx, item) in self.interfaces.iter().enumerate() {
            if !self.rendered_indices.contains(&idx)
                && item.ident == def.header.ident
                && item.module_path == module_path
            {
                self.rendered_indices.insert(idx);
                return Some(item);
            }
        }
        None
    }

    fn remaining(&self) -> Vec<&'a JsonRpcInterface> {
        self.interfaces
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| (!self.rendered_indices.contains(&idx)).then_some(item))
            .collect()
    }
}

/// Renders merged Rust data models, exceptions, modules, and JSON-RPC interfaces.
pub(crate) struct MergedJsonRpcBuilder<'a> {
    renderer: &'a JsonRpcRenderer,
    models: RustRenderer,
    index: TypeIndex,
}

impl<'a> MergedJsonRpcBuilder<'a> {
    /// Prepares a merged document builder for `document`.
    pub(crate) fn new(
        renderer: &'a JsonRpcRenderer,
        document: &JsonRpcHirDocument,
    ) -> IdlcResult<Self> {
        let model_props = crate::macros::hashmap! {
            crate::targets::ENABLE_METADATA_PROPERTY => false,
            "enable_default_derive" => false,
            "bounded_runtime" => "::xidl_jsonrpc"
        };
        let models = RustRenderer::new(model_props)?.with_spec(&document.spec);
        let index = TypeIndex::from_spec(&document.spec, renderer.properties());
        Ok(Self {
            renderer,
            models,
            index,
        })
    }

    /// Renders all declarations in `document` in merged module order.
    pub(crate) fn render(&self, document: &JsonRpcHirDocument) -> IdlcResult<Vec<String>> {
        let spec = if document.interfaces.is_empty() {
            crate::generate::utils::strip_interfaces(document.spec.clone())
        } else {
            document.spec.clone()
        };
        let defs = spec.0.iter().collect::<Vec<_>>();
        let mut walk = ScopeWalk::new(&document.interfaces);
        let mut out = self.render_scope(&defs, &[], &mut walk)?;
        let leftover = walk.remaining();
        if !leftover.is_empty() {
            out.extend(self.render_synthetic_interfaces(&leftover, &[])?);
        }
        Ok(out)
    }

    fn render_scope(
        &self,
        defs: &[&hir::Definition],
        module_path: &[String],
        walk: &mut ScopeWalk<'_>,
    ) -> IdlcResult<Vec<String>> {
        let mut out = Vec::new();
        let parent_dep = self.module_is_deprecated(defs)?;

        for &def in defs {
            out.extend(self.render_model_def(def, module_path, parent_dep)?);
        }

        for &def in defs {
            if let hir::Definition::InterfaceDcl(iface) = def {
                out.extend(self.render_interface_nested_defs(iface, module_path, parent_dep)?);
                if let Some(rpc_iface) = walk.match_interface(iface, module_path) {
                    let builder = InterfaceBuilder::new(self.renderer, &self.index, rpc_iface);
                    let rendered = builder.render(parent_dep)?;
                    out.extend(rendered.source);
                }
            }
        }

        out.extend(self.render_submodules(defs, module_path, walk)?);
        Ok(out)
    }

    fn render_model_def(
        &self,
        def: &hir::Definition,
        module_path: &[String],
        parent_dep: bool,
    ) -> IdlcResult<Vec<String>> {
        if matches!(
            def,
            hir::Definition::ModuleDcl(_)
                | hir::Definition::InterfaceDcl(_)
                | hir::Definition::Pragma(_)
                | hir::Definition::AnnotationDcl(_)
        ) {
            return Ok(Vec::new());
        }
        let scope = JsonRpcTypeScope::new(&self.index, module_path);
        let render_scope = RustRenderScope::with_resolver(module_path, &scope);
        let mut out = self
            .models
            .render_definition_in_scope(def, render_scope)?
            .source;
        if let hir::Definition::ExceptDcl(except_dcl) = def {
            let helper = ExceptionRpcBuilder::new(self.renderer, &self.index).render(
                except_dcl,
                module_path,
                parent_dep,
            )?;
            out.push(helper);
        }
        Ok(out)
    }

    fn render_interface_nested_defs(
        &self,
        iface: &hir::InterfaceDcl,
        module_path: &[String],
        parent_dep: bool,
    ) -> IdlcResult<Vec<String>> {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return Ok(Vec::new());
        };
        let Some(body) = &def.interface_body else {
            return Ok(Vec::new());
        };
        let iface_dep = parent_dep || TypeIndex::has_deprecated(&iface.annotations);
        let mut out = Vec::new();
        for export in &body.0 {
            let lifted = match export {
                hir::Export::TypeDcl(ty) => Some(hir::Definition::TypeDcl(ty.clone())),
                hir::Export::ConstDcl(c) => Some(hir::Definition::ConstDcl(c.clone())),
                hir::Export::ExceptDcl(ex) => Some(hir::Definition::ExceptDcl(ex.clone())),
                hir::Export::OpDcl(_) | hir::Export::AttrDcl(_) => None,
            };
            if let Some(nested_def) = lifted {
                out.extend(self.render_model_def(&nested_def, module_path, iface_dep)?);
            }
        }
        Ok(out)
    }

    fn render_submodules(
        &self,
        defs: &[&hir::Definition],
        module_path: &[String],
        walk: &mut ScopeWalk<'_>,
    ) -> IdlcResult<Vec<String>> {
        let mut out = Vec::new();
        let mut order = Vec::new();
        let mut grouped: HashMap<String, Vec<&hir::ModuleDcl>> = HashMap::new();

        for &def in defs {
            if let hir::Definition::ModuleDcl(module) = def {
                grouped
                    .entry(module.ident.clone())
                    .or_insert_with(|| {
                        order.push(module.ident.clone());
                        Vec::new()
                    })
                    .push(module);
            }
        }

        for name in order {
            let modules = grouped.remove(&name).unwrap_or_default();
            let inner_defs = modules
                .iter()
                .flat_map(|module| module.definition.iter())
                .collect::<Vec<_>>();
            let mut next_path = module_path.to_vec();
            next_path.push(name.clone());
            let definitions = self.render_scope(&inner_defs, &next_path, walk)?;
            if definitions.is_empty() {
                continue;
            }
            let mut attrs = Vec::new();
            for module in &modules {
                if let Some(attr) = rust_deprecated_attr(&[&module.annotations])? {
                    attrs.push(attr);
                    attrs.push("allow(deprecated)".to_string());
                    break;
                }
            }
            let rendered = self.renderer.render_template(
                "module.rs.j2",
                &ModuleRenderContext {
                    ident: RustIdent::escape(&name),
                    attrs: &attrs,
                    definitions: &definitions,
                },
            )?;
            out.push(rendered);
        }

        Ok(out)
    }

    fn render_synthetic_interfaces(
        &self,
        interfaces: &[&JsonRpcInterface],
        module_path: &[String],
    ) -> IdlcResult<Vec<String>> {
        let mut out = Vec::new();
        let mut module_order = Vec::new();

        for &iface in interfaces {
            if iface.module_path == module_path {
                let builder = InterfaceBuilder::new(self.renderer, &self.index, iface);
                out.extend(builder.render(false)?.source);
            } else if iface.module_path.len() > module_path.len()
                && iface.module_path[..module_path.len()] == *module_path
            {
                let next = iface.module_path[module_path.len()].clone();
                if !module_order.contains(&next) {
                    module_order.push(next);
                }
            }
        }

        for name in module_order {
            let mut next_path = module_path.to_vec();
            next_path.push(name.clone());
            let definitions = self.render_synthetic_interfaces(interfaces, &next_path)?;
            if !definitions.is_empty() {
                let empty_attrs: [String; 0] = [];
                let rendered = self.renderer.render_template(
                    "module.rs.j2",
                    &ModuleRenderContext {
                        ident: RustIdent::escape(&name),
                        attrs: &empty_attrs,
                        definitions: &definitions,
                    },
                )?;
                out.push(rendered);
            }
        }

        Ok(out)
    }

    fn module_is_deprecated(&self, defs: &[&hir::Definition]) -> IdlcResult<bool> {
        for &def in defs {
            if let hir::Definition::ModuleDcl(module) = def
                && rust_deprecated_attr(&[&module.annotations])?.is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
