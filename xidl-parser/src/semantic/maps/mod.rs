//! Map declarations and the records that promote their keys.
//!
//! Only inheritance, typedefs, and flattening propagate dynamic wire keys.
//! An ordinary non-flattened map field does not promote its enclosing struct.

#[cfg(test)]
mod tests;

use crate::hir::{self, ConstrTypeDcl, Definition, TypeDcl, TypeSpec, TypedefType};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Declarations with dynamic wire keys, indexed by canonical IDL path.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MapSources(BTreeMap<String, MapSource>);

/// Dynamic wire-key metadata for one map typedef or map-carrying record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSource {
    /// Whether the declaration is a map alias or a record promoting map keys.
    pub kind: MapKind,
    /// Canonical origin of the underlying declaration when reached via an alias or import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<MapOrigin>,
}

/// Canonical declaration origin of an aliased or imported map source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapOrigin {
    /// Canonical IDL path segments of the originating declaration.
    pub path: Vec<String>,
    /// Importing unit metadata when the origin was bound from another compilation unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<MapSourceUnit>,
}

/// Compilation unit metadata for a map source imported across units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSourceUnit {
    /// Import prefix prepended when binding declarations from the source unit.
    pub prefix: String,
    /// Leading version module segment when the imported path is versioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Classification of a declaration carrying dynamic wire keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapKind {
    /// A direct map typedef or an alias resolving to one.
    Map,
    /// A struct promoting dynamic map keys through flattening or inheritance.
    Record,
}

impl MapSources {
    /// Returns `true` when no map-bearing declarations have been recorded.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Looks up dynamic wire-key metadata for a canonical IDL `path`.
    pub fn get(&self, path: &str) -> Option<&MapSource> {
        self.0.get(path)
    }

    /// Binds exported `sources` from an imported `unit` under `{unit}::{path}`.
    ///
    /// Preserves existing origin and unit metadata for transitive re-exports, and
    /// marks the leading path segment as a version when `versioned` returns `true`.
    pub fn bind(&mut self, unit: &str, sources: &Self, versioned: impl Fn(&str) -> bool) {
        for (path, source) in &sources.0 {
            let mut source = source.clone();
            let origin = source.origin.get_or_insert_with(|| MapOrigin::local(path));
            origin.unit.get_or_insert_with(|| MapSourceUnit {
                prefix: unit.to_owned(),
                version: origin.path.first().filter(|head| versioned(head)).cloned(),
            });
            self.0.insert(format!("{unit}::{path}"), source);
        }
    }

    /// Analyzes `spec` using already-bound `imports` and records all map-bearing paths.
    pub fn record(&mut self, spec: &crate::hir::Specification, imports: &Self) {
        let mut index = Index {
            objects: BTreeMap::new(),
            names: hir::DeclarationNames::collect(&spec.0),
            imports,
        };
        index.collect(&spec.0, "");
        let mut visited = BTreeSet::new();
        for path in index.objects.keys() {
            index.lookup(path, &mut visited, self);
        }
    }
}

impl MapOrigin {
    fn local(path: &str) -> Self {
        Self {
            path: path.split("::").map(str::to_owned).collect(),
            unit: None,
        }
    }
}

enum Object<'a> {
    Map,
    Alias(&'a hir::ScopedName),
    Record(&'a hir::StructDcl),
    InlineAlias(String),
}

struct Index<'a> {
    objects: BTreeMap<String, Object<'a>>,
    names: hir::DeclarationNames,
    imports: &'a MapSources,
}

impl<'a> Index<'a> {
    fn collect(&mut self, definitions: &'a [Definition], prefix: &str) {
        let key = |ident: &str| format!("{prefix}{ident}");
        for def in definitions {
            match def {
                Definition::ModuleDcl(module) => {
                    self.collect(&module.definition, &format!("{prefix}{}::", module.ident));
                }
                Definition::TypeDcl(TypeDcl::TypedefDcl(alias)) => {
                    for decl in &alias.decl {
                        if !matches!(decl, hir::Declarator::SimpleDeclarator(_)) {
                            continue;
                        }
                        let object = match &alias.ty {
                            TypedefType::TypeSpec(TypeSpec::MapType(_)) => Object::Map,
                            TypedefType::TypeSpec(TypeSpec::ScopedName(name)) => {
                                Object::Alias(name)
                            }
                            TypedefType::ConstrTypeDcl(ConstrTypeDcl::StructDcl(record)) => {
                                self.objects
                                    .insert(key(&record.ident), Object::Record(record));
                                Object::InlineAlias(key(&record.ident))
                            }
                            _ => continue,
                        };
                        self.objects.insert(key(decl.name()), object);
                    }
                }
                Definition::TypeDcl(TypeDcl::ConstrTypeDcl(ConstrTypeDcl::StructDcl(record)))
                | Definition::ConstrTypeDcl(ConstrTypeDcl::StructDcl(record)) => {
                    self.objects
                        .insert(key(&record.ident), Object::Record(record));
                }
                _ => {}
            }
        }
    }

    fn lookup(
        &self,
        path: &str,
        visited: &mut BTreeSet<String>,
        resolved: &mut MapSources,
    ) -> Option<MapSource> {
        if !visited.insert(path.to_owned()) {
            return resolved.0.get(path).cloned();
        }
        let mut resolve = |name: &hir::ScopedName| {
            if !name.is_root
                && let Some(source) = self.imports.0.get(&name.name.join("::"))
            {
                return Some(source.clone());
            }
            let mut scope: Vec<_> = path.split("::").map(str::to_owned).collect();
            scope.pop();
            let key = self.names.resolve(&scope, name)?.name.join("::");
            let mut source = self.lookup(&key, visited, resolved)?;
            source.origin.get_or_insert_with(|| MapOrigin::local(&key));
            Some(source)
        };
        let own = |kind| MapSource { kind, origin: None };
        let source = match self.objects.get(path)? {
            Object::Map => own(MapKind::Map),
            Object::Alias(name) => resolve(name)?,
            Object::InlineAlias(key) => {
                let mut source = self.lookup(key, visited, resolved)?;
                source.origin = Some(MapOrigin::local(key));
                source
            }
            Object::Record(record) => {
                let has_map = record.parent.iter().any(|name| resolve(name).is_some())
                    || record.member.iter().any(|member| {
                        !hir::is_skipped(&member.annotations)
                            && member
                                .ident
                                .iter()
                                .any(|decl| matches!(decl, hir::Declarator::SimpleDeclarator(_)))
                            && hir::has_annotation(&member.annotations, "flatten")
                            && match &member.ty {
                                TypeSpec::MapType(_) => true,
                                TypeSpec::ScopedName(name) => resolve(name).is_some(),
                                _ => false,
                            }
                    });
                if !has_map {
                    return None;
                }
                own(MapKind::Record)
            }
        };
        resolved.0.insert(path.to_owned(), source.clone());
        Some(source)
    }
}
