use std::collections::{HashMap, HashSet};

use crate::generate::typescript::definition::contexts::{FieldTypeContext, TaggedCase, TsType};
use crate::generate::typescript::definition::names::ts_ident;
use crate::generate::utils::declarator_name;
use xidl_parser::hir;

const ROOT_PREFIX: &str = "$xidl_root.";

/// Lexical TypeScript scope index for resolving root and module-relative IDL names.
#[derive(Default)]
pub(super) struct TypeScope {
    members_by_module: HashMap<Vec<String>, HashSet<String>>,
}

impl TypeScope {
    /// Builds a lexical declaration index across `spec`.
    pub(super) fn from_spec(spec: &hir::Specification) -> Self {
        let mut scope = Self::default();
        scope.collect_defs(&spec.0, &[]);
        scope
    }

    /// Resolves `name` from `module_path`, flagging `root_used` only when shadowed.
    pub(super) fn resolve_name(
        &self,
        name: &hir::ScopedName,
        module_path: &[String],
        root_used: &mut bool,
    ) -> String {
        let parts = name
            .name
            .iter()
            .map(|part| ts_ident(part))
            .collect::<Vec<_>>();
        if parts.is_empty() {
            return "unknown".to_string();
        }
        let joined = parts.join(".");
        if name.is_root && self.is_shadowed(&parts[0], module_path) {
            *root_used = true;
            format!("{ROOT_PREFIX}{joined}")
        } else {
            joined
        }
    }

    /// Maps an HIR `TypeSpec` into a `TsType` using lexical scope resolution.
    pub(super) fn ts_type(
        &self,
        ty: &hir::TypeSpec,
        module_path: &[String],
        root_used: &mut bool,
    ) -> TsType {
        let raw = TsType::from_type_spec_with_scoped(ty, &|scoped| {
            let parts = scoped
                .name
                .iter()
                .map(|part| ts_ident(part))
                .collect::<Vec<_>>();
            if parts.is_empty() {
                "unknown".to_string()
            } else if scoped.is_root {
                format!("{ROOT_PREFIX}{}", parts.join("."))
            } else {
                parts.join(".")
            }
        });
        self.normalize_ts_type(raw, module_path, root_used)
    }

    /// Rewrites `$xidl_root.` prefixes inside `TsType` unless shadowed in `module_path`.
    pub(super) fn normalize_ts_type(
        &self,
        ty: TsType,
        module_path: &[String],
        root_used: &mut bool,
    ) -> TsType {
        match ty {
            TsType::ScopedName(raw) => {
                if let Some(stripped) = raw.strip_prefix(ROOT_PREFIX) {
                    let first = stripped.split('.').next().unwrap_or(stripped);
                    if self.is_shadowed(first, module_path) {
                        *root_used = true;
                        TsType::ScopedName(raw)
                    } else {
                        TsType::ScopedName(stripped.to_string())
                    }
                } else {
                    TsType::ScopedName(raw)
                }
            }
            TsType::Sequence(inner) => TsType::Sequence(Box::new(self.normalize_ts_type(
                *inner,
                module_path,
                root_used,
            ))),
            TsType::Map(inner) => TsType::Map(Box::new(self.normalize_ts_type(
                *inner,
                module_path,
                root_used,
            ))),
            TsType::Template { ident, args } => TsType::Template {
                ident,
                args: args
                    .into_iter()
                    .map(|arg| self.normalize_ts_type(arg, module_path, root_used))
                    .collect(),
            },
            TsType::InlineStruct(fields) => TsType::InlineStruct(
                fields
                    .into_iter()
                    .map(|field| FieldTypeContext {
                        prop: field.prop,
                        ty: self.normalize_ts_type(field.ty, module_path, root_used),
                        optional: field.optional,
                        doc: field.doc,
                    })
                    .collect(),
            ),
            TsType::Union(variants) => TsType::Union(
                variants
                    .into_iter()
                    .map(|variant| self.normalize_ts_type(variant, module_path, root_used))
                    .collect(),
            ),
            TsType::Tagged { member, case } => TsType::Tagged {
                member,
                case: Box::new(TaggedCase {
                    labels: case.labels,
                    payload: self.normalize_ts_type(case.payload, module_path, root_used),
                }),
            },
            other => other,
        }
    }

    fn is_shadowed(&self, first_ident: &str, module_path: &[String]) -> bool {
        for depth in 1..=module_path.len() {
            let prefix = &module_path[..depth];
            if self
                .members_by_module
                .get(prefix)
                .is_some_and(|set| set.contains(first_ident))
            {
                return true;
            }
        }
        false
    }

    fn record(&mut self, module_path: &[String], raw_ident: &str) {
        self.members_by_module
            .entry(module_path.to_vec())
            .or_default()
            .insert(ts_ident(raw_ident));
    }

    fn collect_defs(&mut self, defs: &[hir::Definition], module_path: &[String]) {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    self.record(module_path, &module.ident);
                    let mut next = module_path.to_vec();
                    next.push(module.ident.clone());
                    self.collect_defs(&module.definition, &next);
                }
                hir::Definition::ConstrTypeDcl(constr) => self.collect_constr(constr, module_path),
                hir::Definition::TypeDcl(ty) => self.collect_type_dcl(ty, module_path),
                hir::Definition::ExceptDcl(except) => self.record(module_path, &except.ident),
                hir::Definition::InterfaceDcl(iface) => self.collect_iface(iface, module_path),
                _ => {}
            }
        }
    }

    fn collect_iface(&mut self, iface: &hir::InterfaceDcl, module_path: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return;
        };
        self.record(module_path, &def.header.ident);
        let Some(body) = &def.interface_body else {
            return;
        };
        let mut next = module_path.to_vec();
        next.push(def.header.ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(ty) => self.collect_type_dcl(ty, &next),
                hir::Export::ExceptDcl(except) => self.record(&next, &except.ident),
                _ => {}
            }
        }
    }

    fn collect_type_dcl(&mut self, ty: &hir::TypeDcl, module_path: &[String]) {
        match ty {
            hir::TypeDcl::ConstrTypeDcl(constr) => self.collect_constr(constr, module_path),
            hir::TypeDcl::TypedefDcl(typedef) => {
                for decl in &typedef.decl {
                    self.record(module_path, declarator_name(decl));
                }
            }
            hir::TypeDcl::NativeDcl(native) => self.record(module_path, &native.decl.0),
        }
    }

    fn collect_constr(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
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
        self.record(module_path, ident);
    }
}
