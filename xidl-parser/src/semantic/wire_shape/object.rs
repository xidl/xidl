use super::{ShapeError, WireShapes};
use crate::hir::{
    self, ConstrTypeDcl, Declaration, Declarator, ElementSpec, ElementSpecTy, StructDcl, TypeSpec,
    TypedefType,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Treatment of keys left over after consuming every declared and promoted key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RemainingKeys<T> {
    /// Discard unknown keys.
    Ignore,
    /// Reject unknown keys.
    Reject,
    /// Decode remaining values into a flattened map.
    Collect(T),
}

/// The unit and projection containing a declaration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WireDocument {
    /// Import prefix of the declaring unit.
    pub unit: String,
    /// Canonical projection name, absent on an unversioned unit.
    pub version: Option<String>,
}

/// Location of a type supplying a field or value constraint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WireOrigin {
    /// Absent when inspecting a local type without an import binding.
    pub document: Option<WireDocument>,
    /// Qualified declaration name within the unit.
    pub path: String,
}

/// Resolved source of a collector in the current projection.
#[derive(Debug)]
pub enum WireValue<'a> {
    /// Value type in this projection.
    Local(&'a TypeSpec),
    /// An imported declaration owns the value type.
    Imported(&'a ValueOrigin),
}

/// A declared field keeps its defining scope when promoted into another object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireField {
    /// Qualified name of the struct that declares this field.
    pub origin: WireOrigin,
    /// The declaring object's extra-key rule, without its value type.
    pub owner_rule: RemainingKeys<()>,
    /// Whether the field may be omitted.
    pub is_optional: bool,
}

/// A named declaration supplying the type of an imported catch-all value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ValueOrigin {
    /// The element type of a map alias.
    Map(WireOrigin),
    /// The catch-all on the complete struct.
    Struct(WireOrigin),
    /// An unrestricted value alias.
    Any(WireOrigin),
}

/// One object boundary after inheritance and field promotion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectShape<T> {
    /// Fields indexed by effective wire name, excluding skipped members.
    pub fields: BTreeMap<String, WireField>,
    /// Direct or inherited members whose name changes or disappears on the wire.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub non_wire_members: BTreeSet<String>,
    /// Local analysis borrows the value type. Imports reference its declaration.
    pub remaining: RemainingKeys<T>,
}

/// Promotable types keyed by their projected declaration names.
pub type WireExports = BTreeMap<String, ObjectShape<ValueOrigin>>;

enum Source<'a> {
    Type(&'a TypeSpec),
    Parent(&'a hir::ScopedName),
    Named(Declaration<'a>),
}

enum Resolved<'a> {
    Struct(String, &'a StructDcl),
    Map(ValueOrigin, &'a TypeSpec),
    Imported(&'a ObjectShape<ValueOrigin>),
}

impl<'a> WireShapes<'a> {
    fn origin(&self, path: &str) -> WireOrigin {
        WireOrigin {
            document: self.document.clone(),
            path: path.to_owned(),
        }
    }

    /// Bind the direct imports visible to this projection.
    pub fn with_imports(
        mut self,
        imports: impl IntoIterator<Item = (&'a str, &'a WireExports)>,
    ) -> Self {
        self.imports = imports.into_iter().collect();
        self
    }

    /// Records field owners before the interface is passed to downstream units.
    /// A re-export keeps the document that declared its fields and value types.
    pub fn exports(mut self, document: WireDocument) -> WireExports {
        self.document = Some(document);
        self.declarations
            .iter()
            .filter_map(|(name, declaration)| {
                let resolved = self.resolve(name, Source::Named((*declaration)?)).ok()?;
                let export = match resolved {
                    Resolved::Imported(shape) => shape.clone(),
                    Resolved::Map(origin, _) => ObjectShape {
                        fields: BTreeMap::new(),
                        non_wire_members: BTreeSet::new(),
                        remaining: RemainingKeys::Collect(origin),
                    },
                    Resolved::Struct(ref origin, _) => {
                        let owner = self.origin(origin);
                        let object = self.shape(resolved).ok()?;
                        let remaining = match object.remaining {
                            RemainingKeys::Ignore => RemainingKeys::Ignore,
                            RemainingKeys::Reject => RemainingKeys::Reject,
                            RemainingKeys::Collect(_) => {
                                RemainingKeys::Collect(ValueOrigin::Struct(owner))
                            }
                        };
                        ObjectShape {
                            fields: object.fields,
                            non_wire_members: object.non_wire_members,
                            remaining,
                        }
                    }
                };
                Some((name.clone(), export))
            })
            .collect()
    }

    /// Resolves a complete named struct (or alias) in this projection.
    pub fn object(&self, path: &str) -> Result<ObjectShape<WireValue<'a>>, ShapeError> {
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
    ) -> Result<ObjectShape<WireValue<'a>>, ShapeError> {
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

    fn shape(&self, resolved: Resolved<'a>) -> Result<ObjectShape<WireValue<'a>>, ShapeError> {
        let (path, def) = match resolved {
            Resolved::Struct(path, def) => (path, def),
            Resolved::Map(..) => return Err(ShapeError::MapPayload),
            Resolved::Imported(imported) => {
                let remaining = match &imported.remaining {
                    RemainingKeys::Ignore => RemainingKeys::Ignore,
                    RemainingKeys::Reject => RemainingKeys::Reject,
                    RemainingKeys::Collect(value @ ValueOrigin::Struct(_)) => {
                        RemainingKeys::Collect(WireValue::Imported(value))
                    }
                    RemainingKeys::Collect(_) => return Err(ShapeError::MapPayload),
                };
                return Ok(ObjectShape {
                    fields: imported.fields.clone(),
                    non_wire_members: imported.non_wire_members.clone(),
                    remaining,
                });
            }
        };
        let mut shape = ObjectShape {
            fields: BTreeMap::new(),
            non_wire_members: BTreeSet::new(),
            remaining: if def.is_final() {
                RemainingKeys::Reject
            } else {
                RemainingKeys::Ignore
            },
        };
        // Remember each owner's policy while walking the same promotion graph.
        let mut owner_rules = BTreeMap::new();
        // A base contributes model properties too. A promoted struct contributes
        // only wire fields and keeps its model properties under its wrapper.
        let mut pending = vec![(path, def, BTreeSet::new(), true)];
        while let Some((path, def, mut ancestors, in_owner)) = pending.pop() {
            if !ancestors.insert(path.clone()) {
                return Err(ShapeError::CyclicPromotion(path));
            }
            if def.is_final() {
                owner_rules.insert(path.clone(), RemainingKeys::Reject);
            }
            // Inherited copies no longer identify the declaring struct.
            for parent in &def.parent {
                let Resolved::Struct(base, def) = self.resolve(&path, Source::Parent(parent))?
                else {
                    return Err(ShapeError::ExpectedStruct);
                };
                pending.push((base, def, ancestors.clone(), in_owner));
            }
            for field in def
                .member
                .iter()
                .filter(|field| !hir::is_skipped(&field.annotations))
            {
                for decl in &field.ident {
                    if !hir::has_annotation(&field.annotations, "flatten") {
                        let key = hir::effective_wire_name(
                            decl.name(),
                            &field.annotations,
                            &def.annotations,
                        );
                        if in_owner && key != decl.name() {
                            shape.non_wire_members.insert(decl.name().to_owned());
                        }
                        let entry = WireField {
                            origin: self.origin(&path),
                            owner_rule: RemainingKeys::Ignore,
                            is_optional: field.is_optional(),
                        };
                        if shape.fields.insert(key.clone(), entry).is_some() {
                            return Err(ShapeError::DuplicateKey { path, key });
                        }
                        continue;
                    }
                    let name = decl.name();
                    if in_owner {
                        shape.non_wire_members.insert(name.to_owned());
                    }
                    if matches!(decl, Declarator::ArrayDeclarator(_)) {
                        return Err(ShapeError::PromotedArray(format!("{path}::{name}")));
                    }
                    let collector =
                        match self
                            .resolve(&path, Source::Type(&field.ty))
                            .map_err(|source| ShapeError::InvalidPromotion {
                                field: format!("{path}::{name}"),
                                source: Box::new(source),
                            })? {
                            Resolved::Struct(child, def) => {
                                pending.push((child, def, ancestors.clone(), false));
                                continue;
                            }
                            Resolved::Map(_, value) => WireValue::Local(value),
                            Resolved::Imported(imported) => {
                                for (key, field) in &imported.fields {
                                    if shape.fields.insert(key.clone(), field.clone()).is_some() {
                                        return Err(ShapeError::DuplicateKey {
                                            path,
                                            key: key.clone(),
                                        });
                                    }
                                }
                                let RemainingKeys::Collect(value) = &imported.remaining else {
                                    continue;
                                };
                                WireValue::Imported(value)
                            }
                        };
                    match shape.remaining {
                        RemainingKeys::Ignore => {
                            // A collector also consumes the leftovers of every enclosing promotion.
                            for ancestor in &ancestors {
                                owner_rules.insert(ancestor.clone(), RemainingKeys::Collect(()));
                            }
                            shape.remaining = RemainingKeys::Collect(collector);
                        }
                        RemainingKeys::Reject => {
                            return Err(ShapeError::FinalCatchAll(format!("{path}::{name}")));
                        }
                        RemainingKeys::Collect(_) => {
                            return Err(ShapeError::MultipleCatchAll(format!("{path}::{name}")));
                        }
                    }
                }
            }
        }
        for field in shape.fields.values_mut() {
            if field.origin.document == self.document
                && let Some(rule) = owner_rules.get(&field.origin.path)
            {
                field.owner_rule = rule.clone();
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
                Source::Type(TypeSpec::ScopedName(name)) | Source::Parent(name) => {
                    if !name.is_root
                        && let Some((unit, parts)) = name.name.split_first()
                        && let Some(import) = self.imports.get(unit.as_str())
                    {
                        return import
                            .get(&parts.join("::"))
                            .map(Resolved::Imported)
                            .ok_or_else(|| ShapeError::UnresolvedStruct(name.idl_name()));
                    }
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
                Source::Type(TypeSpec::MapType(map)) => {
                    return Ok(Resolved::Map(
                        ValueOrigin::Map(self.origin(path)),
                        &map.value,
                    ));
                }
                Source::Type(
                    ty @ (TypeSpec::AnyType | TypeSpec::ObjectType | TypeSpec::ValueBaseType),
                ) => return Ok(Resolved::Map(ValueOrigin::Any(self.origin(path)), ty)),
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
                Source::Named(Declaration::Alias(TypedefType::ConstrTypeDcl(ty), _)) => {
                    let ConstrTypeDcl::StructDcl(def) = ty else {
                        return Err(ShapeError::IncompleteStruct(path.to_owned()));
                    };
                    let origin = path.rsplit_once("::").map_or_else(
                        || def.ident.clone(),
                        |(scope, _)| format!("{scope}::{}", def.ident),
                    );
                    return Ok(Resolved::Struct(origin, def));
                }
                Source::Named(Declaration::Constructed(ty)) => {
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
