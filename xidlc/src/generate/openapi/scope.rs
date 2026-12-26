use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::scope::resolve_canonical;
use crate::openapi::schema::Schema;
use crate::openapi::{Ref, RefOr};
use crate::targets::OpenApiFilename;
use xidl_parser::hir;
use xidl_parser::semantic::{MapKind, MapSources};

use super::units::{DocumentUnits, ImportedSchema};
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

/// A case writes its tag inline. Only a schema reference needs the enum
/// component, regardless of whether the reference occurs before or after the union.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EnumUse {
    Standalone,
    TagOnly,
    Referenced,
}

/// Names of the components emitted by this document, including later declarations.
pub(crate) struct SchemaNames {
    local: BTreeSet<String>,
    enums: BTreeMap<String, Cell<EnumUse>>,
    typedefs: BTreeMap<String, (Vec<String>, hir::TypeSpec)>,
    maps: MapSources,
}

impl SchemaNames {
    pub(crate) fn collect(spec: &hir::Specification, units: &DocumentUnits) -> Self {
        let mut maps = MapSources::default();
        maps.record(spec, &units.maps);
        let mut names = Self {
            local: BTreeSet::new(),
            enums: BTreeMap::new(),
            typedefs: BTreeMap::new(),
            maps,
        };
        names.collect_definitions(&spec.0, &[]);
        names
    }

    pub(super) fn tag_only(&self, name: &str) -> bool {
        self.enums
            .get(name)
            .is_some_and(|usage| usage.get() == EnumUse::TagOnly)
    }

    fn insert(&mut self, module_path: &[String], ident: &str) {
        self.local.insert(
            module_path
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(ident))
                .collect::<Vec<_>>()
                .join("::"),
        );
    }

    fn collect_definitions(&mut self, definitions: &[hir::Definition], module_path: &[String]) {
        for definition in definitions {
            match definition {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = module_path.to_vec();
                    nested.push(module.ident.clone());
                    self.collect_definitions(&module.definition, &nested);
                }
                hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(constr))
                | hir::Definition::ConstrTypeDcl(constr) => {
                    self.collect_constructed(constr, module_path)
                }
                hir::Definition::TypeDcl(hir::TypeDcl::TypedefDcl(alias)) => {
                    for decl in &alias.decl {
                        let ident = declarator_name(decl);
                        self.insert(module_path, ident);
                        if matches!(decl, hir::Declarator::SimpleDeclarator(_))
                            && let hir::TypedefType::TypeSpec(spec) = &alias.ty
                        {
                            let key = module_path
                                .iter()
                                .map(String::as_str)
                                .chain(std::iter::once(ident))
                                .collect::<Vec<_>>()
                                .join("::");
                            self.typedefs
                                .insert(key, (module_path.to_vec(), spec.clone()));
                        }
                    }
                    if let hir::TypedefType::ConstrTypeDcl(constr) = &alias.ty {
                        self.collect_constructed(constr, module_path);
                    }
                }
                hir::Definition::ExceptDcl(exception) => self.insert(module_path, &exception.ident),
                _ => {}
            }
        }
    }

    fn collect_constructed(&mut self, constr: &hir::ConstrTypeDcl, module_path: &[String]) {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => &def.ident,
            hir::ConstrTypeDcl::EnumDcl(def) => {
                self.enums.insert(
                    scoped_name(module_path, &def.ident),
                    Cell::new(EnumUse::Standalone),
                );
                &def.ident
            }
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return;
            }
        };
        self.insert(module_path, ident);
    }
}

/// Maps canonical schema names to references in the target document format.
#[derive(Clone, Copy)]
pub(super) enum ReferenceStyle {
    Components,
}

impl ReferenceStyle {
    /// Formats a canonical name in the current document.
    pub(super) fn local(self, name: &str) -> Ref {
        match self {
            Self::Components => Ref::from_schema_name(name),
        }
    }

    /// Qualifies a schema reference with the imported document's filename.
    pub(super) fn external(self, schema: ImportedSchema<'_>) -> Ref {
        let document = match self {
            Self::Components => OpenApiFilename::render(schema.unit, schema.version),
        };
        let mut reference = self.local(&schema.path.join("."));
        reference.ref_location.insert_str(0, &document);
        reference
    }
}

/// Declaration scope used while rendering schemas.
#[derive(Clone, Copy)]
pub(crate) struct SchemaScope<'a> {
    names: &'a SchemaNames,
    pub(crate) module_path: &'a [String],
    units: &'a DocumentUnits,
    style: ReferenceStyle,
}

impl<'a> SchemaScope<'a> {
    pub(super) fn new(
        names: &'a SchemaNames,
        units: &'a DocumentUnits,
        style: ReferenceStyle,
    ) -> Self {
        Self {
            names,
            module_path: &[],
            units,
            style,
        }
    }

    /// Keeps schema and operation diagnostics in declaration order across nested modules.
    pub(super) fn visit(
        self,
        definitions: &[hir::Definition],
        visitor: &mut impl FnMut(&hir::Definition, SchemaScope<'_>) -> IdlcResult<()>,
    ) -> IdlcResult<()> {
        for definition in definitions {
            if let hir::Definition::ModuleDcl(module) = definition {
                let mut path = self.module_path.to_vec();
                path.push(module.ident.clone());
                self.in_module(&path).visit(&module.definition, visitor)?;
            } else {
                visitor(definition, self)?;
            }
        }
        Ok(())
    }

    pub(crate) fn in_module(self, module_path: &'a [String]) -> Self {
        Self {
            module_path,
            ..self
        }
    }

    /// Reference to a declaration in this module.
    pub(super) fn schema_ref(self, ident: &str) -> RefOr<Schema> {
        self.local_reference(&scoped_name(self.module_path, ident))
            .into()
    }

    fn local_reference(self, name: &str) -> Ref {
        if let Some(usage) = self.names.enums.get(name) {
            usage.set(EnumUse::Referenced);
        }
        self.style.local(name)
    }

    pub(super) fn note_discriminator(self, switch: &hir::SwitchTypeSpec) {
        if let hir::SwitchTypeSpec::ScopedName(name) = switch
            && self.units.resolve(name).is_none()
            && let Some(key) = self.local_key(name)
            && let Some(usage) = self.names.enums.get(&key.replace("::", "."))
            && usage.get() == EnumUse::Standalone
        {
            usage.set(EnumUse::TagOnly);
        }
    }

    /// Resolves a flattened reference to its defining declaration, including aliases.
    pub(super) fn map_source(self, name: &hir::ScopedName) -> Option<(MapKind, Ref)> {
        let (maps, key) = if self.units.resolve(name).is_some() {
            (&self.units.maps, name.name.join("::"))
        } else {
            (&self.names.maps, self.local_key(name)?)
        };
        let source = maps.get(&key)?;
        let reference = match &source.origin {
            Some(origin) => match &origin.unit {
                Some(unit) => self.style.external(ImportedSchema {
                    unit: &unit.prefix,
                    version: unit.version.as_deref(),
                    path: &origin.path,
                }),
                None => self.style.local(&origin.path.join(".")),
            },
            None => self.style.local(&key.replace("::", ".")),
        };
        Some((source.kind, reference))
    }

    /// Resolves an import before searching the enclosing scopes for a local name.
    pub(super) fn schema_reference(self, name: &hir::ScopedName) -> IdlcResult<RefOr<Schema>> {
        let reference = match self.units.resolve(name) {
            Some(schema) => self.style.external(schema),
            None => self.local_reference(&self.resolve(name)?),
        };
        Ok(reference.into())
    }

    /// Resolves the sequence upper bound for a direct or typedef-aliased sequence type.
    pub(super) fn sequence_max_items(self, ty: &hir::TypeSpec) -> Option<usize> {
        let mut current = ty;
        let mut module_path = self.module_path;
        let mut visited = BTreeSet::new();
        loop {
            match current {
                hir::TypeSpec::SequenceType(seq) => {
                    return seq
                        .len
                        .as_ref()
                        .and_then(|len| hir::const_expr_to_i64(&len.0))
                        .filter(|size| *size >= 0)
                        .map(|size| size as usize);
                }
                hir::TypeSpec::ScopedName(name) => {
                    let key = resolve_canonical(module_path, name, |candidate| {
                        self.names.typedefs.contains_key(candidate)
                    })?;
                    if !visited.insert(key.clone()) {
                        return None;
                    }
                    let (target_module, target_ty) = self.names.typedefs.get(&key)?;
                    module_path = target_module.as_slice();
                    current = target_ty;
                }
                _ => return None,
            }
        }
    }

    fn local_key(self, name: &hir::ScopedName) -> Option<String> {
        resolve_canonical(self.module_path, name, |key| self.names.local.contains(key))
    }

    fn resolve(self, name: &hir::ScopedName) -> IdlcResult<String> {
        self.local_key(name)
            .map(|name| name.replace("::", "."))
            .ok_or_else(|| {
                IdlcError::rpc(format!(
                    "OpenAPI type '{}' does not resolve in scope '{}'",
                    name.name.join("::"),
                    self.module_path.join("::")
                ))
            })
    }
}
