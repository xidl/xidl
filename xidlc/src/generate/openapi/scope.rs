use std::collections::BTreeSet;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::scope::resolve_canonical;
use crate::openapi::schema::Schema;
use crate::openapi::{OpenApiFilename, Ref, RefOr};
use crate::units::{MapKind, MapSources};
use xidl_parser::hir;

use super::naming::scoped_name;
use super::units::{DocumentUnits, ImportedSchema};

/// Names of the components emitted by this document, including later declarations.
pub(crate) struct SchemaNames {
    local: BTreeSet<String>,
    maps: MapSources,
}

impl SchemaNames {
    pub(crate) fn collect(spec: &hir::Specification, units: &DocumentUnits) -> Self {
        let mut maps = MapSources::default();
        maps.record(spec, &units.maps);
        let mut names = Self {
            local: BTreeSet::new(),
            maps,
        };
        names.collect_definitions(&spec.0, &[]);
        names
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
                        self.insert(module_path, &super::naming::declarator_name(decl));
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
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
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
        let name = scoped_name(self.module_path, ident);
        self.style.local(&name).into()
    }

    /// Resolves a flattened reference to its defining declaration, including aliases.
    pub(super) fn map_source(self, name: &hir::ScopedName) -> Option<(MapKind, Ref)> {
        let (maps, key) = if self.units.resolve(name).is_some() {
            (&self.units.maps, name.name.join("::"))
        } else {
            (
                &self.names.maps,
                resolve_canonical(self.module_path, name, |key| self.names.local.contains(key))?,
            )
        };
        let source = maps.0.get(&key)?;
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
            None => self.style.local(&self.resolve(name)?),
        };
        Ok(reference.into())
    }

    fn resolve(self, name: &hir::ScopedName) -> IdlcResult<String> {
        resolve_canonical(self.module_path, name, |key| self.names.local.contains(key))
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
