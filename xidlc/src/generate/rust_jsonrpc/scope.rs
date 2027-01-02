use std::collections::{HashMap, HashSet};

use crate::generate::rust::RustScopedNameResolver;
use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::utils::declarator_name;
use xidl_parser::hir;

const SEP: &str = "::";
const SUPER_SEG: &str = "super";

/// Lexical declaration and deprecation index for a JSON-RPC compilation unit.
#[derive(Default)]
pub(crate) struct TypeIndex {
    known_items: HashSet<String>,
    known_modules: HashSet<String>,
    deprecated_items: HashSet<String>,
    module_renames: HashMap<Vec<String>, String>,
    imported_prefixes: HashSet<String>,
}

impl TypeIndex {
    /// Indexes declarations, module renames, deprecations, and imported units.
    pub(crate) fn from_spec(spec: &hir::Specification, props: &hir::ParserProperties) -> Self {
        let mut index = Self::default();
        for import in crate::units::UnitImportMeta::from_properties(props) {
            index.imported_prefixes.insert(import.prefix);
        }
        index.index_defs(&spec.0, &[], false);
        index
    }

    /// Returns whether `canonical` names an indexed declaration.
    pub(crate) fn contains(&self, canonical: &str) -> bool {
        self.known_items.contains(canonical)
    }

    /// Resolves `name` from lexical `scope` to its canonical `"::"`-joined declaration key.
    pub(crate) fn resolve_canonical(
        &self,
        scope: &[String],
        name: &hir::ScopedName,
    ) -> Option<String> {
        if name.is_root {
            let candidate = name.name.join(SEP);
            return self.contains(&candidate).then_some(candidate);
        }
        for len in (0..=scope.len()).rev() {
            let mut parts = scope[..len].to_vec();
            parts.extend(name.name.iter().cloned());
            let candidate = parts.join(SEP);
            if self.contains(&candidate) {
                return Some(candidate);
            }
        }
        None
    }

    /// Returns the wire segment name for `module_path` honoring `@name` / `@rename`.
    pub(crate) fn module_wire_segments(&self, module_path: &[String]) -> Vec<String> {
        let mut out = Vec::with_capacity(module_path.len());
        for depth in 1..=module_path.len() {
            let prefix = &module_path[..depth];
            let segment = self
                .module_renames
                .get(prefix)
                .cloned()
                .unwrap_or_else(|| module_path[depth - 1].clone());
            out.push(segment);
        }
        out
    }

    /// Reports whether any scoped reference inside `ty` targets a `@deprecated` item.
    pub(crate) fn type_references_deprecated(&self, scope: &[String], ty: &hir::TypeSpec) -> bool {
        match ty {
            hir::TypeSpec::ScopedName(name) => self
                .resolve_canonical(scope, name)
                .is_some_and(|canonical| self.deprecated_items.contains(&canonical)),
            hir::TypeSpec::SequenceType(seq) => self.type_references_deprecated(scope, &seq.ty),
            hir::TypeSpec::MapType(map) => {
                self.type_references_deprecated(scope, &map.key)
                    || self.type_references_deprecated(scope, &map.value)
            }
            hir::TypeSpec::TemplateType(tpl) => tpl
                .args
                .iter()
                .any(|arg| self.type_references_deprecated(scope, arg)),
            _ => false,
        }
    }

    /// Reports whether `annotations` carries `@deprecated`.
    pub(crate) fn has_deprecated(annotations: &[hir::Annotation]) -> bool {
        hir::has_annotation(annotations, "deprecated")
    }

    fn canonical_key(module_path: &[String], ident: &str) -> String {
        if module_path.is_empty() {
            ident.to_string()
        } else {
            format!("{}{SEP}{ident}", module_path.join(SEP))
        }
    }

    fn record_item(&mut self, module_path: &[String], ident: &str, deprecated: bool) {
        let key = Self::canonical_key(module_path, ident);
        self.known_items.insert(key.clone());
        if deprecated {
            self.deprecated_items.insert(key);
        }
    }

    fn index_defs(
        &mut self,
        defs: &[hir::Definition],
        module_path: &[String],
        parent_deprecated: bool,
    ) {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut next = module_path.to_vec();
                    next.push(module.ident.clone());
                    self.known_modules.insert(next.join(SEP));
                    if let Some(rename) = hir::field_rename(&module.annotations) {
                        self.module_renames.entry(next.clone()).or_insert(rename);
                    }
                    let mod_dep = parent_deprecated || Self::has_deprecated(&module.annotations);
                    self.index_defs(&module.definition, &next, mod_dep);
                }
                hir::Definition::ConstrTypeDcl(constr) => {
                    self.index_constr(constr, module_path, parent_deprecated);
                }
                hir::Definition::TypeDcl(type_dcl) => {
                    self.index_type_dcl(type_dcl, module_path, parent_deprecated);
                }
                hir::Definition::ConstDcl(const_dcl) => {
                    let dep = parent_deprecated || Self::has_deprecated(&const_dcl.annotations);
                    self.record_item(module_path, &const_dcl.ident, dep);
                }
                hir::Definition::ExceptDcl(except) => {
                    let dep = parent_deprecated || Self::has_deprecated(&except.annotations);
                    self.record_item(module_path, &except.ident, dep);
                }
                hir::Definition::InterfaceDcl(iface) => {
                    self.index_interface(iface, module_path, parent_deprecated);
                }
                hir::Definition::Pragma(_) | hir::Definition::AnnotationDcl(_) => {}
            }
        }
    }

    fn index_interface(
        &mut self,
        iface: &hir::InterfaceDcl,
        module_path: &[String],
        parent_deprecated: bool,
    ) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &iface.decl else {
            return;
        };
        let iface_dep = parent_deprecated || Self::has_deprecated(&iface.annotations);
        self.record_item(module_path, &def.header.ident, iface_dep);
        let Some(body) = &def.interface_body else {
            return;
        };
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(ty) => self.index_type_dcl(ty, module_path, iface_dep),
                hir::Export::ConstDcl(c) => {
                    let dep = iface_dep || Self::has_deprecated(&c.annotations);
                    self.record_item(module_path, &c.ident, dep);
                }
                hir::Export::ExceptDcl(ex) => {
                    let dep = iface_dep || Self::has_deprecated(&ex.annotations);
                    self.record_item(module_path, &ex.ident, dep);
                }
                hir::Export::OpDcl(_) | hir::Export::AttrDcl(_) => {}
            }
        }
    }

    fn index_type_dcl(
        &mut self,
        type_dcl: &hir::TypeDcl,
        module_path: &[String],
        parent_deprecated: bool,
    ) {
        match type_dcl {
            hir::TypeDcl::ConstrTypeDcl(constr) => {
                self.index_constr(constr, module_path, parent_deprecated);
            }
            hir::TypeDcl::TypedefDcl(typedef) => {
                if let hir::TypedefType::ConstrTypeDcl(constr) = &typedef.ty {
                    self.index_constr(constr, module_path, parent_deprecated);
                }
                let dep = parent_deprecated || Self::has_deprecated(&typedef.annotations);
                for decl in &typedef.decl {
                    self.record_item(module_path, declarator_name(decl), dep);
                }
            }
            hir::TypeDcl::NativeDcl(native) => {
                let dep = parent_deprecated || Self::has_deprecated(&native.annotations);
                self.record_item(module_path, &native.decl.0, dep);
            }
        }
    }

    fn index_constr(
        &mut self,
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
        parent_deprecated: bool,
    ) {
        let (ident, annotations) = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::EnumDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::UnionDef(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::BitsetDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::BitmaskDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return;
            }
        };
        let dep = parent_deprecated || Self::has_deprecated(annotations);
        self.record_item(module_path, ident, dep);
    }
}

/// Scoped Rust path resolver for one declaration and output module site.
#[derive(Clone, Copy)]
pub(crate) struct JsonRpcTypeScope<'a> {
    pub(crate) index: &'a TypeIndex,
    pub(crate) module_path: &'a [String],
}

impl<'a> JsonRpcTypeScope<'a> {
    /// Creates a lexical scope for `module_path` backed by `index`.
    pub(crate) fn new(index: &'a TypeIndex, module_path: &'a [String]) -> Self {
        Self { index, module_path }
    }

    /// Resolves `name` to a module-relative Rust path from `self.module_path`.
    pub(crate) fn render(&self, name: &hir::ScopedName) -> String {
        if let Some(canonical) = self.index.resolve_canonical(self.module_path, name) {
            return Self::relative_path(self.module_path, &canonical);
        }
        self.render_fallback(name)
    }

    /// Renders a relative `super::...` Rust path from `output` to `canonical`.
    pub(crate) fn relative_path(output: &[String], canonical: &str) -> String {
        let target = canonical.split(SEP).collect::<Vec<_>>();
        let common = output
            .iter()
            .zip(&target[..target.len().saturating_sub(1)])
            .take_while(|(left, right)| left.as_str() == **right)
            .count();
        std::iter::repeat_n(SUPER_SEG.to_string(), output.len() - common)
            .chain(target[common..].iter().map(|part| RustIdent::escape(part)))
            .collect::<Vec<_>>()
            .join(SEP)
    }

    fn render_fallback(&self, name: &hir::ScopedName) -> String {
        if name.name.is_empty() {
            return String::new();
        }
        if !name.is_root && matches!(name.name[0].as_str(), "crate" | "super" | "self") {
            let mut parts = vec![name.name[0].clone()];
            parts.extend(name.name[1..].iter().map(|seg| RustIdent::escape(seg)));
            return parts.join(SEP);
        }
        if !name.is_root && self.index.imported_prefixes.contains(&name.name[0]) {
            let mut parts = vec![SUPER_SEG.to_string(); self.module_path.len()];
            parts.push(RustIdent::escape(&name.name[0]));
            parts.extend(name.name[1..].iter().map(|seg| RustIdent::escape(seg)));
            return parts.join(SEP);
        }
        if name.is_root && self.index.known_modules.contains(&name.name[0]) {
            return Self::relative_path(self.module_path, &name.name.join(SEP));
        }
        let joined = name
            .name
            .iter()
            .map(|seg| RustIdent::escape(seg))
            .collect::<Vec<_>>()
            .join(SEP);
        if name.is_root {
            format!("{SEP}{joined}")
        } else {
            joined
        }
    }
}

impl RustScopedNameResolver for JsonRpcTypeScope<'_> {
    fn resolve_type(&self, name: &hir::ScopedName) -> String {
        self.render(name)
    }

    fn resolve_const(&self, name: &hir::ScopedName) -> String {
        if self
            .index
            .resolve_canonical(self.module_path, name)
            .is_none()
            && let Some((variant, parent_parts)) = name.name.split_last()
            && !parent_parts.is_empty()
        {
            let parent = hir::ScopedName {
                name: parent_parts.to_vec(),
                is_root: name.is_root,
            };
            if let Some(canonical) = self.index.resolve_canonical(self.module_path, &parent) {
                let parent_path = Self::relative_path(self.module_path, &canonical);
                let variant_ident = RustIdent::escape(variant);
                return format!("{parent_path}{SEP}{variant_ident}");
            }
        }
        self.render(name)
    }
}
