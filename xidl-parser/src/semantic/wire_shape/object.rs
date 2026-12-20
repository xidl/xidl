use super::{ShapeError, WireShapes};
use crate::hir::{
    self, ConstrTypeDcl, Declaration, Declarator, ElementSpec, ElementSpecTy, StructDcl, TypeSpec,
    TypedefType,
};
use std::collections::BTreeSet;

/// Treatment of keys left over after consuming every declared and promoted key.
#[derive(Debug)]
pub enum RemainingKeys<'a> {
    /// Discard unknown keys.
    Ignore,
    /// Reject unknown keys.
    Reject,
    /// Decode remaining values into a flattened map.
    Collect(&'a TypeSpec),
}

/// One JSON object boundary after inheritance and field promotion.
#[derive(Debug)]
pub struct ObjectShape<'a> {
    /// Distinct wire names, excluding skipped members.
    pub keys: BTreeSet<String>,
    /// How to handle all other keys at this boundary.
    pub remaining: RemainingKeys<'a>,
}

enum Source<'a> {
    Type(&'a TypeSpec),
    Named(Declaration<'a>),
}

enum Resolved<'a> {
    Struct(String, &'a StructDcl),
    Map(&'a TypeSpec),
}

impl<'a> WireShapes<'a> {
    /// Resolves a complete named struct (or alias) in this projection.
    pub fn object(&self, path: &str) -> Result<ObjectShape<'a>, ShapeError> {
        let declaration = self
            .declarations
            .get(path)
            .ok_or_else(|| ShapeError::UnresolvedType(path.to_owned()))?;
        let declaration =
            declaration.ok_or_else(|| ShapeError::AmbiguousStruct(path.to_owned()))?;
        self.shape(self.resolve(path, Source::Named(declaration))?)
    }

    /// Resolves an internally tagged case's object before reserving its tag key.
    pub fn payload(
        &self,
        union: &str,
        element: &'a ElementSpec,
    ) -> Result<ObjectShape<'a>, ShapeError> {
        if matches!(element.value, Declarator::ArrayDeclarator(_)) {
            return Err(ShapeError::ArrayPayload);
        }
        let resolved = match &element.ty {
            ElementSpecTy::TypeSpec(ty) => self.resolve(union, Source::Type(ty))?,
            ElementSpecTy::ConstrTypeDcl(ty) => self.resolve(
                &format!("{union}::{}", ty.ident()),
                Source::Named(Declaration::Constructed(ty)),
            )?,
        };
        self.shape(resolved)
    }

    fn shape(&self, resolved: Resolved<'a>) -> Result<ObjectShape<'a>, ShapeError> {
        let Resolved::Struct(path, def) = resolved else {
            return Err(ShapeError::MapPayload);
        };
        let mut shape = ObjectShape {
            keys: BTreeSet::new(),
            remaining: if def.is_final() {
                RemainingKeys::Reject
            } else {
                RemainingKeys::Ignore
            },
        };
        // A flattened struct contributes its fields, not a second object boundary.
        let mut pending = vec![(path, def, BTreeSet::new())];
        while let Some((path, def, mut ancestors)) = pending.pop() {
            if !ancestors.insert(path.clone()) {
                return Err(ShapeError::CyclicPromotion(path));
            }
            for field in def
                .members()
                .filter(|field| !hir::is_skipped(&field.annotations))
            {
                for decl in &field.ident {
                    if !hir::has_annotation(&field.annotations, "flatten") {
                        let key = hir::effective_wire_name(
                            decl.name(),
                            &field.annotations,
                            &def.annotations,
                        );
                        if !shape.keys.insert(key.clone()) {
                            return Err(ShapeError::DuplicateKey { path, key });
                        }
                        continue;
                    }
                    let name = decl.name();
                    if matches!(decl, Declarator::ArrayDeclarator(_)) {
                        return Err(ShapeError::PromotedArray(format!("{path}::{name}")));
                    }
                    match self
                        .resolve(&path, Source::Type(&field.ty))
                        .map_err(|source| ShapeError::InvalidPromotion {
                            field: format!("{path}::{name}"),
                            source: Box::new(source),
                        })? {
                        Resolved::Struct(child, def) => {
                            pending.push((child, def, ancestors.clone()))
                        }
                        Resolved::Map(value) => match shape.remaining {
                            RemainingKeys::Ignore => {
                                shape.remaining = RemainingKeys::Collect(value)
                            }
                            RemainingKeys::Reject => {
                                return Err(ShapeError::FinalCatchAll(format!("{path}::{name}")));
                            }
                            RemainingKeys::Collect(_) => {
                                return Err(ShapeError::MultipleCatchAll(format!(
                                    "{path}::{name}"
                                )));
                            }
                        },
                    }
                }
            }
        }
        Ok(shape)
    }

    fn resolve<'s>(
        &'s self,
        mut path: &'s str,
        mut source: Source<'a>,
    ) -> Result<Resolved<'a>, ShapeError> {
        let mut aliases = BTreeSet::new();
        loop {
            source = match source {
                Source::Type(TypeSpec::ScopedName(name)) => {
                    let mut scope = path.split("::").map(str::to_owned).collect::<Vec<_>>();
                    scope.pop();
                    let (key, declaration) = name
                        .resolve_in_scope(&scope, |parts| {
                            self.declarations.get_key_value(&parts.join("::"))
                        })
                        .ok_or_else(|| ShapeError::UnresolvedStruct(name.idl_name()))?;
                    path = key;
                    Source::Named(
                        declaration.ok_or_else(|| ShapeError::AmbiguousType(path.to_owned()))?,
                    )
                }
                Source::Type(TypeSpec::MapType(map)) => return Ok(Resolved::Map(&map.value)),
                Source::Type(
                    ty @ (TypeSpec::AnyType | TypeSpec::ObjectType | TypeSpec::ValueBaseType),
                ) => return Ok(Resolved::Map(ty)),
                Source::Type(_) => {
                    return Err(ShapeError::ExpectedStruct);
                }
                Source::Named(Declaration::Alias(_, Declarator::ArrayDeclarator(_))) => {
                    return Err(ShapeError::ArrayAlias(path.to_owned()));
                }
                Source::Named(Declaration::Alias(TypedefType::TypeSpec(ty), _)) => {
                    if !aliases.insert(path) {
                        return Err(ShapeError::CyclicAlias(path.to_owned()));
                    }
                    Source::Type(ty)
                }
                Source::Named(
                    Declaration::Alias(TypedefType::ConstrTypeDcl(ty), _)
                    | Declaration::Constructed(ty),
                ) => {
                    let ConstrTypeDcl::StructDcl(def) = ty else {
                        return Err(ShapeError::IncompleteStruct(path.to_owned()));
                    };
                    return Ok(Resolved::Struct(path.to_owned(), def));
                }
                Source::Named(Declaration::Other(_)) => {
                    return Err(ShapeError::NotStruct(path.to_owned()));
                }
            };
        }
    }
}
