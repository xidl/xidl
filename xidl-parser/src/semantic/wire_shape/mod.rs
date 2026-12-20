//! JSON wire facts derived from one projected specification.

mod error;
mod imports;
mod object;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::hir::{
    self, Annotation, ConstrTypeDcl, Declaration, DeclarationNames, Specification, StructDcl,
    UnionDef,
};
pub use error::ShapeError;
pub use imports::{IMPORT_PROPERTY, ImportedDeclaration, WireImports};
pub use object::{
    ObjectShape, RemainingKeys, ValueOrigin, WireDocument, WireExports, WireField, WireOrigin,
    WireValue,
};
use std::collections::{BTreeMap, BTreeSet};

/// Location of the discriminator in a union's wire representation.
#[derive(Debug, PartialEq, Eq)]
pub enum UnionLayout {
    /// Content negotiation selects the representation.
    Http,
    /// Separate tag and payload members.
    Adjacent,
    /// Tag and payload members share a single object.
    Internal { member: String },
}

impl UnionDef {
    /// Returns the layout of a validated union in this projection.
    pub fn wire_layout(&self) -> UnionLayout {
        if hir::has_annotation(&self.annotations, "http") {
            return UnionLayout::Http;
        }
        match discriminator(&self.annotations) {
            Some(member) => UnionLayout::Internal { member },
            None => UnionLayout::Adjacent,
        }
    }
}

fn discriminator(annotations: &[Annotation]) -> Option<String> {
    let annotation = annotations.iter().find(|annotation| {
        !matches!(annotation, Annotation::ScopedName { name, .. } if name.is_root || name.name.len() != 1)
            && hir::annotation_name(annotation) == Some("discriminator")
    })?;
    let mut params = hir::normalize_annotation_params(hir::annotation_params(annotation)?);
    params.remove("name").or_else(|| params.remove("value"))
}

fn extensibility(annotations: &[Annotation]) -> impl Iterator<Item = &str> {
    annotations
        .iter()
        .filter_map(|annotation| match annotation {
            Annotation::Final => Some("FINAL"),
            Annotation::Appendable => Some("APPENDABLE"),
            Annotation::Mutable => Some("MUTABLE"),
            Annotation::Extensibility { kind } => Some(kind.as_str()),
            _ => None,
        })
}

impl StructDcl {
    /// Whether this struct rejects undeclared keys at its object boundary.
    pub fn is_final(&self) -> bool {
        extensibility(&self.annotations).any(|kind| kind.eq_ignore_ascii_case("FINAL"))
    }
}

/// Wire behavior a generator must implement to emit a type faithfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireRequirement {
    /// A tagged object rather than adjacent tag and payload members.
    InternalTag,
    /// An object whose undeclared keys must be rejected.
    ClosedObject,
}

/// Lexical lookup for type aliases, case payloads and flattened members.
pub struct WireShapes<'a> {
    document: Option<WireDocument>,
    imports: BTreeMap<&'a str, &'a WireExports>,
    // An ambiguous declaration shadows outer scopes but cannot prove a wire shape.
    declarations: BTreeMap<String, Option<Declaration<'a>>>,
}

impl<'a> WireShapes<'a> {
    /// Indexes declarations after version filtering and struct inheritance.
    pub fn new(spec: &'a Specification) -> Self {
        let is_forward = |binding| {
            matches!(
                binding,
                Declaration::Constructed(
                    ConstrTypeDcl::StructForwardDcl(_) | ConstrTypeDcl::UnionForwardDcl(_)
                )
            )
        };
        let mut declarations = BTreeMap::new();
        DeclarationNames::walk(&spec.0, "", &mut |path, declaration| {
            declarations
                .entry(path.to_owned())
                .and_modify(|binding: &mut Option<Declaration<'a>>| {
                    if !is_forward(declaration) {
                        *binding = binding.is_some_and(is_forward).then_some(declaration);
                    }
                })
                .or_insert(Some(declaration));
        });
        Self {
            declarations,
            document: None,
            imports: BTreeMap::new(),
        }
    }

    /// Finds the resolved union declaration at a projected path.
    pub fn union(&self, path: &str) -> Option<&'a UnionDef> {
        match self.declarations.get(path)?.as_ref()? {
            Declaration::Constructed(ConstrTypeDcl::UnionDef(def)) => Some(def),
            _ => None,
        }
    }

    /// Enumerates the opted-in behaviors by fully qualified declaration name.
    pub fn requirements(&self) -> impl Iterator<Item = (&str, WireRequirement)> {
        self.declarations.iter().filter_map(|(path, declaration)| {
            let requirement = match declaration.as_ref()? {
                Declaration::Constructed(ConstrTypeDcl::StructDcl(def)) if def.is_final() => {
                    WireRequirement::ClosedObject
                }
                Declaration::Constructed(ConstrTypeDcl::UnionDef(def))
                    if matches!(def.wire_layout(), UnionLayout::Internal { .. }) =>
                {
                    WireRequirement::InternalTag
                }
                _ => return None,
            };
            Some((path.as_str(), requirement))
        })
    }
}

impl super::Analysis {
    pub(crate) fn check_wire_shapes(
        &self,
        spec: &Specification,
        version: Option<&str>,
        bag: &mut DiagnosticBag,
    ) {
        let index = std::cell::LazyCell::new(|| self.wire.shapes(spec));
        DeclarationNames::walk(&spec.0, "", &mut |path, declaration| {
            let Declaration::Constructed(ty) = declaration else {
                return;
            };
            let mut report = |message: String| {
                let prefix = version
                    .map(|id| format!("version '{id}': "))
                    .unwrap_or_default();
                bag.push(
                    Diagnostic::error(
                        DiagnosticCode::SemanticError,
                        0..0,
                        format!("{prefix}{path}: {message}"),
                    )
                    .with_location(path.to_owned()),
                );
            };
            match ty {
                ConstrTypeDcl::StructDcl(def) => {
                    let mut kinds = extensibility(&def.annotations);
                    if let Some(first) = kinds.next()
                        && kinds.any(|other| !first.eq_ignore_ascii_case(other))
                    {
                        report("conflicting extensibility annotations".into());
                    } else if def.is_final()
                        && let Err(reason) = index.object(path)
                    {
                        report(reason.to_string());
                    }
                }
                ConstrTypeDcl::UnionDef(def) => {
                    let Some(member) = discriminator(&def.annotations) else {
                        return;
                    };
                    if matches!(def.wire_layout(), UnionLayout::Http) {
                        report("@discriminator cannot be combined with @http".into());
                        return;
                    }
                    let shapes = &*index;
                    if matches!(shapes.declarations.get(path), Some(None)) {
                        report("ambiguous union declaration".into());
                        return;
                    }
                    let mut tags = BTreeSet::new();
                    for case in &def.case {
                        let name = case.element.value.name();
                        for tag in case.wire_labels() {
                            if !tags.insert(tag.clone()) {
                                report(format!("case '{name}' has ambiguous wire tag '{tag}'"));
                            }
                        }
                        match shapes.payload(path, &case.element) {
                            Err(reason) => report(format!("case '{name}': {reason}")),
                            Ok(shape) if shape.fields.contains_key(&member) => report(format!(
                                "case '{name}' has a wire key '{member}' that collides with @discriminator"
                            )),
                            Ok(_) => {}
                        }
                    }
                }
                ConstrTypeDcl::UnionForwardDcl(def)
                    if discriminator(&def.annotations).is_some() =>
                {
                    report("@discriminator requires a complete union".into())
                }
                ConstrTypeDcl::StructForwardDcl(def)
                    if extensibility(&def.annotations)
                        .any(|kind| kind.eq_ignore_ascii_case("FINAL")) =>
                {
                    report("@final requires a complete struct".into())
                }
                _ => {}
            }
        });
    }
}

#[cfg(test)]
mod tests;
