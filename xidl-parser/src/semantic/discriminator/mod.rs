//! Validate an internal tag against the fields visible on its projected payload.

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::error::{ParseError, ParserResult};
use crate::hir::{
    self, Annotation, ConstrTypeDcl, Declaration, DeclarationNames, Declarator, ElementSpecTy,
    ScopedName, Specification, TypeSpec, TypedefType,
};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// Generation property carrying the declared wire keys of imported structs.
pub const STRUCT_FIELDS_PROPERTY: &str = "xidl_struct_fields";

/// Static wire names keyed by the IDL path of a struct or a struct alias.
/// Map entries are dynamic and therefore do not appear here.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct StructFields(BTreeMap<String, BTreeSet<String>>);

impl hir::UnionDef {
    /// Returns the property holding an internal tag, or `None` for the default layout.
    pub fn discriminator(&self) -> Option<String> {
        let annotation = self
            .annotations
            .iter()
            .find(|annotation| annotation.is_discriminator())?;
        let mut params = hir::normalize_annotation_params(hir::annotation_params(annotation)?);
        params.remove("name").or_else(|| params.remove("value"))
    }
}

impl Annotation {
    fn is_discriminator(&self) -> bool {
        !matches!(self, Self::ScopedName { name, .. } if name.is_root || name.name.len() != 1)
            && hir::annotation_name(self) == Some("discriminator")
    }
}

impl StructFields {
    /// Whether there are any imported struct declarations.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Qualifies a dependency's exported declarations with its import prefix.
    pub fn bind(&mut self, prefix: &str, exports: &Self) {
        self.0.extend(
            exports
                .0
                .iter()
                .map(|(name, fields)| (format!("{prefix}::{name}"), fields.clone())),
        );
    }

    /// Records the wire fields exported by a single version projection.
    pub fn record(&mut self, spec: &Specification, imports: &Self) {
        let index = Index::new(spec, imports);
        let mut cache = FieldCache::new();
        for name in index.declarations.keys() {
            if let Some(fields) = index.fields(name, &mut cache) {
                self.0.insert(name.clone(), fields);
            }
        }
    }

    pub(crate) fn validate(
        spec: &Specification,
        props: &hir::ParserProperties,
    ) -> ParserResult<()> {
        let imports = match props.get(STRUCT_FIELDS_PROPERTY) {
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|error| ParseError::Message(format!("imported struct fields: {error}")))?,
            None => Self::default(),
        };
        let mut bag = DiagnosticBag::new();
        imports.check(spec, &mut bag);
        bag.check_errors()
    }

    pub(crate) fn check(&self, spec: &Specification, bag: &mut DiagnosticBag) {
        let mut cache = FieldCache::new();
        let index = std::cell::LazyCell::new(|| Index::new(spec, self));
        DeclarationNames::walk(&spec.0, "", &mut |path, declaration| {
            let Declaration::Constructed(ty) = declaration else {
                return;
            };
            let mut report = |message: String| {
                bag.push(
                    Diagnostic::error(
                        DiagnosticCode::SemanticError,
                        0..0,
                        format!("{path}: {message}"),
                    )
                    .with_location(path.to_owned()),
                );
            };
            let union = match ty {
                ConstrTypeDcl::UnionForwardDcl(def)
                    if def.annotations.iter().any(Annotation::is_discriminator) =>
                {
                    report("@discriminator requires a complete union".into());
                    return;
                }
                ConstrTypeDcl::UnionDef(def) => def,
                _ => return,
            };
            let Some(tag) = union.discriminator() else {
                return;
            };
            if hir::has_annotation(&union.annotations, "http") {
                report("@discriminator cannot be combined with @http".into());
                return;
            }
            for case in &union.case {
                let element = &case.element;
                let name = element.value.name();
                let fields = match (&element.value, &element.ty) {
                    (
                        Declarator::SimpleDeclarator(_),
                        ElementSpecTy::TypeSpec(TypeSpec::ScopedName(ty)),
                    ) => index.resolve(path, ty, &mut cache),
                    (Declarator::SimpleDeclarator(_), ElementSpecTy::ConstrTypeDcl(ty)) => {
                        index.fields(&format!("{path}::{}", ty.ident()), &mut cache)
                    }
                    _ => None,
                };
                match fields {
                    None => report(format!(
                        "@discriminator case '{name}' requires a struct payload"
                    )),
                    Some(keys) if keys.contains(&tag) => report(format!(
                        "case '{name}' has a wire key '{tag}' that collides with @discriminator"
                    )),
                    _ => {}
                }
            }
        });
    }
}

// A missing entry has not been visited. None breaks cycles while resolving a
// path and also caches declarations that do not name a struct.
type FieldCache = BTreeMap<String, Option<BTreeSet<String>>>;

struct Index<'a> {
    imports: &'a StructFields,
    declarations: BTreeMap<String, Declaration<'a>>,
}

impl<'a> Index<'a> {
    fn new(spec: &'a Specification, imports: &'a StructFields) -> Self {
        let mut declarations = BTreeMap::new();
        DeclarationNames::walk(&spec.0, "", &mut |name, decl| {
            if !matches!(
                decl,
                Declaration::Constructed(ConstrTypeDcl::StructForwardDcl(_))
            ) {
                declarations.insert(name.to_owned(), decl);
            }
        });
        Self {
            imports,
            declarations,
        }
    }

    fn resolve(
        &self,
        owner: &str,
        name: &ScopedName,
        cache: &mut FieldCache,
    ) -> Option<BTreeSet<String>> {
        if !name.is_root
            && let Some(fields) = self.imports.0.get(&name.name.join("::"))
        {
            return Some(fields.clone());
        }
        let mut scope = owner.split("::").map(str::to_owned).collect::<Vec<_>>();
        scope.pop();
        let path = name.resolve_in_scope(&scope, |parts| {
            self.declarations
                .get_key_value(&parts.join("::"))
                .map(|(key, _)| key)
        })?;
        self.fields(path, cache)
    }

    fn fields(&self, path: &str, cache: &mut FieldCache) -> Option<BTreeSet<String>> {
        if let Some(fields) = cache.get(path) {
            return fields.clone();
        }
        cache.insert(path.to_owned(), None);
        let fields = self.collect(path, cache);
        cache.insert(path.to_owned(), fields.clone());
        fields
    }

    fn collect(&self, path: &str, cache: &mut FieldCache) -> Option<BTreeSet<String>> {
        let ty = match self.declarations.get(path)? {
            Declaration::Constructed(ty) => ty,
            Declaration::Alias(TypedefType::ConstrTypeDcl(ty), Declarator::SimpleDeclarator(_)) => {
                ty
            }
            Declaration::Alias(
                TypedefType::TypeSpec(TypeSpec::ScopedName(name)),
                Declarator::SimpleDeclarator(_),
            ) => {
                return self.resolve(path, name, cache);
            }
            _ => return None,
        };
        let ConstrTypeDcl::StructDcl(def) = ty else {
            return None;
        };
        let mut fields = BTreeSet::new();
        for parent in &def.parent {
            fields.extend(self.resolve(path, parent, cache)?);
        }
        for member in &def.member {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            if hir::has_annotation(&member.annotations, "flatten") {
                if let TypeSpec::ScopedName(name) = &member.ty {
                    fields.extend(self.resolve(path, name, cache)?);
                }
                continue;
            }
            for decl in &member.ident {
                fields.insert(hir::effective_wire_name(
                    decl.name(),
                    &member.annotations,
                    &def.annotations,
                ));
            }
        }
        Some(fields)
    }
}
