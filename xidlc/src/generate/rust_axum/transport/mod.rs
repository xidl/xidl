mod convert;
mod member;
mod model;
mod names;
mod render;

pub use model::{
    TransportDirection, TransportFieldContext, TransportItemContext, TransportModuleContext,
    TransportModules, TransportTypeDef, TypeRegistry,
};

pub(crate) use convert::{decode_expr, encode_expr};

use super::render::RustAxumRenderer;
use super::scope::TypeScope;
use crate::error::{IdlcError, IdlcResult};
use crate::generate::rust::util::{array_type, declarator_dims_with_resolver, rust_ident};
use crate::generate::utils::declarator_name;
use names::{canonical_name, transport_ident, transport_module};
use render::TransportModuleRenderer;
use std::collections::{BTreeSet, HashMap};
use xidl_parser::hir;

/// Tracks public types that require inbound or outbound transport projections.
pub struct TransportTracker {
    inbound: BTreeSet<String>,
    outbound: BTreeSet<String>,
    inbound_module: String,
    outbound_module: String,
}

impl TransportTracker {
    /// Creates an empty transport tracker for `interface_ident`.
    pub fn new(interface_ident: &str) -> Self {
        Self {
            inbound: BTreeSet::new(),
            outbound: BTreeSet::new(),
            inbound_module: transport_module("in", interface_ident),
            outbound_module: transport_module("out", interface_ident),
        }
    }

    pub(crate) fn map_type(
        &mut self,
        ty: &hir::TypeSpec,
        direction: TransportDirection,
        scope: TypeScope<'_>,
    ) -> IdlcResult<String> {
        let module_name = self.module_name(direction).to_string();
        MapTypeContext {
            direction,
            module_name: &module_name,
            scope,
        }
        .map(ty, Some(self))
    }

    /// Renders tracked inbound and outbound transport modules using `renderer`.
    pub fn render_modules(
        &self,
        registry: &TypeRegistry,
        module_path: &[String],
        renderer: &RustAxumRenderer,
    ) -> IdlcResult<TransportModules> {
        Ok(TransportModules {
            inbound: TransportModuleRenderer {
                direction: TransportDirection::In,
                module_name: &self.inbound_module,
                registry,
                module_path,
                renderer,
            }
            .render(&self.inbound)?,
            outbound: TransportModuleRenderer {
                direction: TransportDirection::Out,
                module_name: &self.outbound_module,
                registry,
                module_path,
                renderer,
            }
            .render(&self.outbound)?,
        })
    }

    fn module_name(&self, direction: TransportDirection) -> &str {
        match direction {
            TransportDirection::In => &self.inbound_module,
            TransportDirection::Out => &self.outbound_module,
        }
    }
}

/// Builds the canonical type registry from top-level HIR declarations.
pub fn build_type_registry(defs: &[hir::Definition]) -> TypeRegistry {
    let mut out = HashMap::new();
    hir::DeclarationNames::visit_declarations(defs, "", &mut |name, kind| {
        if matches!(
            kind,
            hir::DeclarationKind::Type | hir::DeclarationKind::Constant
        ) {
            out.entry(name.to_string())
                .or_insert(TransportTypeDef::Public);
        }
    });
    collect_registry(defs, &[], &mut out);
    out
}

fn collect_registry(defs: &[hir::Definition], module_path: &[String], out: &mut TypeRegistry) {
    for def in defs {
        match def {
            hir::Definition::ModuleDcl(module) => {
                let mut next = module_path.to_vec();
                next.push(module.ident.clone());
                collect_registry(&module.definition, &next, out);
            }
            hir::Definition::TypeDcl(ty) => collect_type_decl(ty, module_path, out),
            hir::Definition::ExceptDcl(def) => {
                out.insert(
                    canonical_name(module_path, &def.ident),
                    TransportTypeDef::Exception(def.clone()),
                );
            }
            hir::Definition::ConstrTypeDcl(c) => {
                collect_type_decl(&hir::TypeDcl::ConstrTypeDcl(c.clone()), module_path, out)
            }
            _ => {}
        }
    }
}

fn collect_type_decl(ty: &hir::TypeDcl, module_path: &[String], out: &mut TypeRegistry) {
    match ty {
        hir::TypeDcl::ConstrTypeDcl(constr) => match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                out.insert(
                    canonical_name(module_path, &def.ident),
                    TransportTypeDef::Struct(def.clone()),
                );
            }
            hir::ConstrTypeDcl::EnumDcl(def) => {
                out.insert(
                    canonical_name(module_path, &def.ident),
                    TransportTypeDef::Enum(def.clone()),
                );
            }
            _ => {}
        },
        hir::TypeDcl::TypedefDcl(def) => {
            for decl in &def.decl {
                out.insert(
                    canonical_name(module_path, declarator_name(decl)),
                    TransportTypeDef::Typedef {
                        ty: def.ty.clone(),
                        declarator: decl.clone(),
                    },
                );
            }
        }
        hir::TypeDcl::NativeDcl(_) => {}
    }
}

/// Direction, module name, and lexical scope for mapping one transport type.
#[derive(Clone, Copy)]
pub(super) struct MapTypeContext<'a> {
    pub(super) direction: TransportDirection,
    pub(super) module_name: &'a str,
    pub(super) scope: TypeScope<'a>,
}

impl<'a> MapTypeContext<'a> {
    fn in_declaration(self, declaration: &'a [String]) -> Self {
        Self {
            scope: self.scope.in_declaration(declaration),
            ..self
        }
    }

    pub(super) fn map(
        self,
        ty: &hir::TypeSpec,
        tracker: Option<&mut TransportTracker>,
    ) -> IdlcResult<String> {
        Ok(match ty {
            hir::TypeSpec::IntegerType(value) => {
                crate::generate::rust::util::rust_integer_type(value)
            }
            hir::TypeSpec::FloatingPtType | hir::TypeSpec::FixedPtType(_) => "f64".to_string(),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => "char".to_string(),
            hir::TypeSpec::Boolean => "bool".to_string(),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                self.scope.types.type_name_with_resolver(ty, &self.scope)?
            }
            hir::TypeSpec::StringType(value) => {
                self.scope.types.string_type(value.bound.as_ref())?
            }
            hir::TypeSpec::WideStringType(value) => {
                self.scope.types.string_type(value.bound.as_ref())?
            }
            hir::TypeSpec::SequenceType(seq) => {
                let element = self.map(&seq.ty, tracker)?;
                self.scope.types.collection_type(
                    crate::generate::rust::types::CollectionKind::Sequence,
                    &[element],
                    seq.len.as_ref(),
                )?
            }
            hir::TypeSpec::MapType(map) => {
                let key_ty = self.scope.public_type(&map.key)?;
                let value_ty = self.map(&map.value, tracker)?;
                self.scope.types.collection_type(
                    crate::generate::rust::types::CollectionKind::Map,
                    &[key_ty, value_ty],
                    map.len.as_ref(),
                )?
            }
            hir::TypeSpec::TemplateType(value) => format!(
                "{}<{}>",
                rust_ident(&value.ident),
                value
                    .args
                    .iter()
                    .map(|arg| self.map(arg, None))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", "),
            ),
            hir::TypeSpec::ScopedName(value) => self.map_scoped(value, tracker)?,
        })
    }

    fn map_scoped(
        self,
        value: &hir::ScopedName,
        tracker: Option<&mut TransportTracker>,
    ) -> IdlcResult<String> {
        let Some(key) = self.scope.resolve(value) else {
            return Ok(self.scope.render(value));
        };
        match self.scope.registry.get(key.as_str()) {
            Some(TransportTypeDef::Struct(_))
            | Some(TransportTypeDef::Exception(_))
            | Some(TransportTypeDef::Enum(_)) => {
                if let Some(tracker) = tracker {
                    self.track(key.as_str(), tracker)?;
                }
                Ok(format!(
                    "{}::{}",
                    self.module_name,
                    transport_ident(key.as_str())
                ))
            }
            Some(TransportTypeDef::Typedef { ty, declarator }) => match ty {
                hir::TypedefType::TypeSpec(ty) => {
                    let mut parent = key.split("::").map(str::to_string).collect::<Vec<_>>();
                    parent.pop();
                    let nested = self.in_declaration(&parent);
                    let base = nested.map(ty, tracker)?;
                    Ok(array_type(
                        &base,
                        &declarator_dims_with_resolver(declarator, &nested.scope),
                    ))
                }
                hir::TypedefType::ConstrTypeDcl(_) => Err(IdlcError::rpc(format!(
                    "unsupported inline typedef transport for '{key}'"
                ))),
            },
            Some(TransportTypeDef::Public) | None => Ok(self.scope.render(value)),
        }
    }

    fn track(self, name: &str, tracker: &mut TransportTracker) -> IdlcResult<()> {
        let inserted = match self.direction {
            TransportDirection::In => tracker.inbound.insert(name.to_string()),
            TransportDirection::Out => tracker.outbound.insert(name.to_string()),
        };
        if !inserted {
            return Ok(());
        }
        if let Some(def) = self
            .scope
            .registry
            .get(name)
            .and_then(TransportTypeDef::record)
        {
            let mut parent = name.split("::").map(str::to_string).collect::<Vec<_>>();
            parent.pop();
            let nested = self.in_declaration(&parent);
            if let Some(base) = def.parent.first() {
                nested.map(&hir::TypeSpec::ScopedName(base.clone()), Some(tracker))?;
            }
            for member in &def.member {
                nested.map(&member.ty, Some(tracker))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
