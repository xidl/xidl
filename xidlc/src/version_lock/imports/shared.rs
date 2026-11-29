//! Declarations and their local references in one unversioned import.

use crate::error::IdlcResult;
use crate::fmt::format_idl_source;
use std::collections::{BTreeMap, BTreeSet};
use xidl_parser::hir::printer::IdlPrinter;
use xidl_parser::hir::{
    AttrDcl, AttrDclInner, AttrDeclarator, DeclarationKind, DeclarationNames, Definition, Export,
    InterfaceDcl, InterfaceDclInner, ScopedName, Specification, VisitScopedNames,
};

pub(super) struct SharedImport {
    pub(super) path: String,
    pub(super) bindings: BTreeSet<String>,
    spec: Specification,
    pub(super) index: DeclarationIndex,
}

impl SharedImport {
    pub(super) fn new(path: String, bindings: BTreeSet<String>, mut spec: Specification) -> Self {
        let mut index = DeclarationIndex {
            names: DeclarationNames::collect(&spec.0),
            ..Default::default()
        };
        index.record(&mut spec.0, &mut Vec::new(), None);
        Self {
            path,
            bindings,
            spec,
            index,
        }
    }

    pub(super) fn render(&self, selected: &BTreeSet<usize>) -> IdlcResult<String> {
        let mut spec = self.spec.clone();
        let selected = selected
            .iter()
            .filter_map(|id| self.index.declarations.get(*id))
            .map(|declaration| declaration.key.clone())
            .collect();
        Self::retain(&mut spec.0, &selected, &mut Vec::new());
        format_idl_source(&IdlPrinter::render(&spec))
    }

    fn retain(
        definitions: &mut Vec<Definition>,
        selected: &BTreeSet<DeclarationKey>,
        scope: &mut Vec<String>,
    ) {
        definitions.retain_mut(|definition| {
            let key = declaration_key(scope, definition);
            match definition {
                Definition::Pragma(_) => true,
                Definition::ModuleDcl(module) => {
                    let keep = key.is_some_and(|key| selected.contains(&key));
                    scope.push(module.ident.clone());
                    Self::retain(&mut module.definition, selected, scope);
                    scope.pop();
                    keep && !module.definition.is_empty()
                }
                Definition::InterfaceDcl(interface) => {
                    let keep = key.is_some_and(|key| selected.contains(&key));
                    if let InterfaceDclInner::InterfaceDef(definition) = &mut interface.decl
                        && let Some(body) = &mut definition.interface_body
                    {
                        let name = definition.header.ident.clone();
                        scope.push(name);
                        body.0
                            .retain(|export| selected.contains(&export_key(scope, export)));
                        scope.pop();
                    }
                    keep
                }
                _ => key.is_some_and(|key| selected.contains(&key)),
            }
        });
        if definitions
            .iter()
            .all(|definition| matches!(definition, Definition::Pragma(_)))
        {
            definitions.clear();
        }
    }
}

/// Stable identity of one declaration, independent of traversal position.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DeclarationKey {
    path: String,
    kind: &'static str,
}

impl DeclarationKey {
    fn scoped(scope: &[String], kind: &'static str, name: &str) -> Self {
        let path = if scope.is_empty() {
            name.to_owned()
        } else {
            format!("{}::{name}", scope.join("::"))
        };
        Self { path, kind }
    }

    fn path(path: String, kind: &'static str) -> Self {
        Self { path, kind }
    }
}

fn declaration_kind(kind: DeclarationKind) -> &'static str {
    match kind {
        DeclarationKind::Scope => "scope",
        DeclarationKind::Type => "type",
        DeclarationKind::Constant => "constant",
        DeclarationKind::Member => "member",
        _ => "declaration",
    }
}

fn declaration_key(scope: &[String], definition: &Definition) -> Option<DeclarationKey> {
    match definition {
        Definition::Pragma(_) => None,
        Definition::AnnotationDcl(annotation) => Some(DeclarationKey::scoped(
            scope,
            "annotation",
            &annotation.ident,
        )),
        _ => {
            let mut key = None;
            DeclarationNames::visit_declarations(
                std::slice::from_ref(definition),
                &scope.join("::"),
                &mut |name, kind| {
                    if key.is_none() {
                        key = Some(DeclarationKey::path(
                            name.to_owned(),
                            declaration_kind(kind),
                        ));
                    }
                },
            );
            key.or_else(|| {
                Some(DeclarationKey::path(
                    format!("{}::{definition:?}", scope.join("::")),
                    "declaration",
                ))
            })
        }
    }
}

fn export_key(scope: &[String], export: &Export) -> DeclarationKey {
    match export {
        Export::TypeDcl(value) => declaration_key(scope, &Definition::TypeDcl(value.clone()))
            .unwrap_or_else(|| DeclarationKey::scoped(scope, "type", "type")),
        Export::ConstDcl(value) => declaration_key(scope, &Definition::ConstDcl(value.clone()))
            .unwrap_or_else(|| DeclarationKey::scoped(scope, "constant", "constant")),
        Export::ExceptDcl(value) => declaration_key(scope, &Definition::ExceptDcl(value.clone()))
            .unwrap_or_else(|| DeclarationKey::scoped(scope, "type", "exception")),
        Export::OpDcl(value) => DeclarationKey::scoped(scope, "operation", &value.ident),
        Export::AttrDcl(value) => attribute_name(value)
            .map(|name| DeclarationKey::scoped(scope, "attribute", name))
            .unwrap_or_else(|| DeclarationKey::scoped(scope, "attribute", "attribute")),
    }
}

fn attribute_name(attribute: &AttrDcl) -> Option<&str> {
    match &attribute.decl {
        AttrDclInner::ReadonlyAttrSpec(spec) => spec
            .declarator
            .declarators()
            .first()
            .map(|declarator| declarator.0.as_str()),
        AttrDclInner::AttrSpec(spec) => match &spec.declarator {
            AttrDeclarator::SimpleDeclarator(declarators) => {
                declarators.first().map(|declarator| declarator.0.as_str())
            }
            AttrDeclarator::WithRaises { declarator, .. } => Some(declarator.0.as_str()),
        },
    }
}

#[derive(Default)]
pub(super) struct DeclarationIndex {
    names: DeclarationNames,
    pub(super) by_name: BTreeMap<String, Vec<usize>>,
    pub(super) declarations: Vec<IndexedDeclaration>,
}

pub(super) struct IndexedDeclaration {
    pub(super) key: DeclarationKey,
    pub(super) scope: Vec<String>,
    pub(super) references: Vec<ScopedName>,
    pub(super) container: Option<usize>,
}

impl DeclarationIndex {
    fn record(
        &mut self,
        definitions: &mut [Definition],
        scope: &mut Vec<String>,
        container: Option<usize>,
    ) {
        for definition in definitions {
            if matches!(definition, Definition::Pragma(_)) {
                continue;
            }
            let Some(key) = declaration_key(scope, definition) else {
                continue;
            };
            match definition {
                Definition::ModuleDcl(module) => {
                    let id = self.declarations.len();
                    let mut references = Vec::new();
                    module
                        .annotations
                        .visit_scoped_names_with_annotations(&mut |name| {
                            references.push(name.clone());
                        });
                    self.declarations.push(IndexedDeclaration {
                        key,
                        scope: scope.clone(),
                        references,
                        container,
                    });
                    scope.push(module.ident.clone());
                    self.record(&mut module.definition, scope, Some(id));
                    scope.pop();
                }
                Definition::InterfaceDcl(interface) => {
                    self.record_interface(interface, scope, container, key);
                }
                Definition::Pragma(_) => {}
                _ => {
                    let id = self.declarations.len();
                    self.record_names(definition, scope, id);
                    let mut references = Vec::new();
                    definition.visit_scoped_names_with_annotations(&mut |name| {
                        references.push(name.clone())
                    });
                    self.declarations.push(IndexedDeclaration {
                        key,
                        scope: scope.clone(),
                        references,
                        container,
                    });
                }
            }
        }
    }

    fn record_interface(
        &mut self,
        interface: &mut InterfaceDcl,
        scope: &mut Vec<String>,
        container: Option<usize>,
        key: DeclarationKey,
    ) {
        let id = self.declarations.len();
        let (name, parents, body) = match &mut interface.decl {
            InterfaceDclInner::InterfaceForwardDcl(forward) => (&forward.ident, None, None),
            InterfaceDclInner::InterfaceDef(definition) => (
                &definition.header.ident,
                definition.header.parent.as_ref(),
                definition.interface_body.as_mut(),
            ),
        };
        let mut references: Vec<_> = parents
            .into_iter()
            .flat_map(|parents| &parents.0)
            .map(|name| name.0.clone())
            .collect();
        interface
            .annotations
            .visit_scoped_names_with_annotations(&mut |name| {
                references.push(name.clone());
            });
        self.declarations.push(IndexedDeclaration {
            key,
            scope: scope.clone(),
            references,
            container,
        });
        scope.push(name.clone());
        if let Some(body) = body {
            for export in &mut body.0 {
                let export_id = self.declarations.len();
                let definition = match export {
                    Export::TypeDcl(value) => Some(Definition::TypeDcl(value.clone())),
                    Export::ConstDcl(value) => Some(Definition::ConstDcl(value.clone())),
                    Export::ExceptDcl(value) => Some(Definition::ExceptDcl(value.clone())),
                    _ => None,
                };
                if let Some(definition) = definition {
                    self.record_names(&definition, scope, export_id);
                }
                let mut references = Vec::new();
                export
                    .visit_scoped_names_with_annotations(&mut |name| references.push(name.clone()));
                self.declarations.push(IndexedDeclaration {
                    key: export_key(scope, export),
                    scope: scope.clone(),
                    references,
                    container: Some(id),
                });
            }
        }
        // Referencing the interface itself keeps its complete callable contract.
        self.by_name
            .entry(scope.join("::"))
            .or_default()
            .extend(id..self.declarations.len());
        scope.pop();
    }

    fn record_names(&mut self, definition: &Definition, scope: &[String], id: usize) {
        DeclarationNames::visit_declarations(
            std::slice::from_ref(definition),
            &scope.join("::"),
            &mut |name, _| self.by_name.entry(name.to_string()).or_default().push(id),
        );
    }

    pub(super) fn resolve(&self, scope: &[String], name: &ScopedName) -> Option<&[usize]> {
        let resolved = self.names.resolve(scope, name)?;
        self.by_name
            .get(&resolved.name.join("::"))
            .map(Vec::as_slice)
    }
}
