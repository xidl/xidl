use std::collections::BTreeMap;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::scope::resolve_canonical;
use crate::openapi::schema::Schema;
use crate::openapi::{OpenApiFilename, Ref, RefOr};
use xidl_parser::hir;

use super::naming::scoped_name;
use super::units::{DocumentUnits, ImportedSchema};

/// Only aliases and structs can contribute promoted fields through a reference.
#[derive(Clone, Copy)]
pub(super) enum Declaration<'a> {
    Alias(&'a hir::TypeSpec),
    Struct(&'a hir::StructDcl),
    Other,
}

/// Index all declarations before rendering, including forward references.
pub(crate) struct SchemaNames<'a>(BTreeMap<String, Declaration<'a>>);

impl<'a> SchemaNames<'a> {
    pub(crate) fn collect(spec: &'a hir::Specification) -> Self {
        let mut names = Self(BTreeMap::new());
        names.collect_definitions(&spec.0, &[]);
        names
    }

    fn insert(&mut self, module_path: &[String], ident: &str, declaration: Declaration<'a>) {
        self.0.insert(
            module_path
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(ident))
                .collect::<Vec<_>>()
                .join("::"),
            declaration,
        );
    }

    fn collect_definitions(&mut self, definitions: &'a [hir::Definition], module_path: &[String]) {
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
                    let declaration = match &alias.ty {
                        hir::TypedefType::TypeSpec(ty) => Declaration::Alias(ty),
                        hir::TypedefType::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(def)) => {
                            Declaration::Struct(def)
                        }
                        _ => Declaration::Other,
                    };
                    for decl in &alias.decl {
                        self.insert(
                            module_path,
                            &super::naming::declarator_name(decl),
                            declaration,
                        );
                    }
                    if let hir::TypedefType::ConstrTypeDcl(constr) = &alias.ty {
                        self.collect_constructed(constr, module_path);
                    }
                }
                hir::Definition::ExceptDcl(exception) => {
                    self.insert(module_path, &exception.ident, Declaration::Other)
                }
                _ => {}
            }
        }
    }

    fn collect_constructed(&mut self, constr: &'a hir::ConstrTypeDcl, module_path: &[String]) {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                return self.insert(module_path, &def.ident, Declaration::Struct(def));
            }
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return;
            }
        };
        self.insert(module_path, ident, Declaration::Other);
    }
}

/// Maps canonical schema names to references in the target document format.
pub(super) enum ReferenceStyle {
    Components,
    #[cfg(feature = "gen-json-schema")]
    Defs {
        version_module: Option<String>,
    },
}

impl ReferenceStyle {
    /// A projection owns only its leading version module. Preserve all nested modules.
    #[cfg(feature = "gen-json-schema")]
    pub(super) fn definition_name<'n>(name: &'n str, version: Option<&str>) -> &'n str {
        match name.split_once('.') {
            Some((module, rest)) if Some(module) == version => rest,
            _ => name,
        }
    }

    #[cfg(feature = "gen-json-schema")]
    fn definition_ref(name: &str, version: Option<&str>) -> Ref {
        let key = Self::definition_name(name, version);
        Ref::new(format!("#/$defs/{key}"))
    }

    /// Formats a canonical name in the current document.
    pub(super) fn local(&self, name: &str) -> Ref {
        match self {
            Self::Components => Ref::from_schema_name(name),
            #[cfg(feature = "gen-json-schema")]
            Self::Defs { version_module } => Self::definition_ref(name, version_module.as_deref()),
        }
    }

    /// Imported references use the target unit's version, independent of the caller's.
    pub(super) fn external(&self, schema: ImportedSchema<'_>) -> Ref {
        let path = schema.path.join(".");
        let (document, mut reference) = match self {
            Self::Components => (
                OpenApiFilename::render(schema.unit, schema.version),
                self.local(&path),
            ),
            #[cfg(feature = "gen-json-schema")]
            Self::Defs { .. } => (
                crate::generate::json_schema::JsonSchemaFilename::render(
                    schema.unit,
                    schema.version,
                ),
                Self::definition_ref(&path, schema.version),
            ),
        };
        reference.ref_location.insert_str(0, &document);
        reference
    }
}

/// Declaration scope used while rendering schemas.
#[derive(Clone, Copy)]
pub(crate) struct SchemaScope<'a> {
    names: &'a SchemaNames<'a>,
    pub(crate) module_path: &'a [String],
    units: &'a DocumentUnits,
    style: &'a ReferenceStyle,
}

impl<'a> SchemaScope<'a> {
    pub(super) fn new(
        names: &'a SchemaNames<'a>,
        units: &'a DocumentUnits,
        style: &'a ReferenceStyle,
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

    /// Resolves an import before searching the enclosing scopes for a local name.
    pub(super) fn schema_reference(self, name: &hir::ScopedName) -> IdlcResult<RefOr<Schema>> {
        let reference = match self.units.resolve(name) {
            Some(schema) => self.style.external(schema),
            None => self.style.local(&self.resolve(name)?.replace("::", ".")),
        };
        Ok(reference.into())
    }

    /// Imported schemas remain external references, with no local declaration to inspect.
    pub(super) fn declaration(
        self,
        name: &hir::ScopedName,
    ) -> IdlcResult<Option<(String, Declaration<'a>)>> {
        if self.units.resolve(name).is_some() {
            return Ok(None);
        }
        let key = self.resolve(name)?;
        Ok(self.names.0.get(&key).map(|value| (key, *value)))
    }

    fn resolve(self, name: &hir::ScopedName) -> IdlcResult<String> {
        resolve_canonical(self.module_path, name, |key| self.names.0.contains_key(key)).ok_or_else(
            || {
                IdlcError::rpc(format!(
                    "OpenAPI type '{}' does not resolve in scope '{}'",
                    name.name.join("::"),
                    self.module_path.join("::")
                ))
            },
        )
    }
}
