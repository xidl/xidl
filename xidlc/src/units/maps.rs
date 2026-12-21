//! Map declarations and the records that promote their keys. Only inheritance,
//! typedefs and flattening propagate a catch-all. An ordinary map field does not.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use xidl_parser::hir::{self, ConstrTypeDcl, Definition, TypeDcl, TypeSpec, TypedefType};

/// Declarations with dynamic wire keys, indexed by canonical IDL path.
/// An empty index is omitted from the compilation protocol.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MapSources(pub(crate) BTreeMap<String, MapSource>);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MapSource {
    pub(crate) kind: MapKind,
    // Only an alias needs to export a different origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) origin: Option<Origin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Origin {
    pub(crate) path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) unit: Option<SourceUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SourceUnit {
    pub(crate) prefix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MapKind {
    Map,
    Record,
}

impl MapSources {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn bind(&mut self, unit: &str, sources: &Self, versioned: impl Fn(&str) -> bool) {
        for (path, source) in &sources.0 {
            let mut source = source.clone();
            let origin = source.origin.get_or_insert_with(|| Origin::local(path));
            origin.unit.get_or_insert_with(|| SourceUnit {
                prefix: unit.to_owned(),
                version: origin.path.first().filter(|head| versioned(head)).cloned(),
            });
            self.0.insert(format!("{unit}::{path}"), source);
        }
    }

    pub(crate) fn record(&mut self, spec: &hir::Specification, imports: &Self) {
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

impl Origin {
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
            source.origin.get_or_insert_with(|| Origin::local(&key));
            Some(source)
        };
        let own = |kind| MapSource { kind, origin: None };
        let source = match self.objects.get(path)? {
            Object::Map => own(MapKind::Map),
            Object::Alias(name) => resolve(name)?,
            Object::InlineAlias(key) => {
                let mut source = self.lookup(key, visited, resolved)?;
                source.origin = Some(Origin::local(key));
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
