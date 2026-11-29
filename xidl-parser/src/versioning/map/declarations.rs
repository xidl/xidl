//! Source declaration identities, collected before lifecycle projection.

use super::model::{OperationSource, OperationSurface, ParameterBindingResolver, TypeSurface};
use crate::error::{ParseError, ParserResult};
use crate::hir::{
    Annotation, ParamDcl, Specification, effective_wire_name, field_rename, is_skipped,
};
use crate::versioning::lifecycle::{Availability, Site, SiteKind, VersionVisitor, availability};
use crate::versioning::timeline::{VersionId, VersionTimeline};
use serde_json::Value;
use std::collections::BTreeMap;

struct Declaration {
    id: usize,
    kind: SiteKind,
    parameter: Option<ParamDcl>,
    availability: Availability,
    wire_name: String,
}

struct DeclarationQuery<'a> {
    path: &'a str,
    kind: SiteKind,
    wire_name: Option<&'a str>,
    parameter_binding: Option<(&'a dyn ParameterBindingResolver, &'a str)>,
}

impl Declaration {
    fn matches(&self, query: &DeclarationQuery<'_>) -> ParserResult<bool> {
        if self.kind != query.kind {
            return Ok(false);
        }
        if let Some((resolver, location)) = query.parameter_binding {
            let Some(parameter) = &self.parameter else {
                return Ok(false);
            };
            let projected = resolver.request(parameter).map_err(|reason| {
                ParseError::Message(format!("version map: {}: {reason}", query.path))
            })?;
            return Ok(projected.is_some_and(|param| {
                param.location == location
                    && query.wire_name.is_none_or(|wire| wire == param.wire_name)
            }));
        }
        Ok(query.wire_name.is_none_or(|wire| wire == self.wire_name))
    }

    fn token(&self) -> String {
        format!("d{}", self.id)
    }
}

/// Source identities selected by declaration kind, availability and wire binding.
pub(super) struct SourceDeclarations<'a> {
    timeline: &'a VersionTimeline,
    next_id: usize,
    declarations: BTreeMap<String, Vec<Declaration>>,
    owners: BTreeMap<String, Vec<Annotation>>,
}

impl<'a> SourceDeclarations<'a> {
    /// Indexes declarations before lifecycle projection removes their origin.
    pub(super) fn collect(
        spec: &Specification,
        timeline: &'a VersionTimeline,
    ) -> ParserResult<Self> {
        let mut index = Self {
            timeline,
            next_id: 0,
            declarations: BTreeMap::new(),
            owners: BTreeMap::new(),
        };
        index.walk(&spec.0, "", Availability::full())?;
        Ok(index)
    }

    /// Attaches direct member identities to projected type descriptors.
    pub(super) fn stamp_types(
        &self,
        types: &mut BTreeMap<String, TypeSurface>,
        version: VersionId,
    ) -> ParserResult<()> {
        for (type_name, surface) in types {
            for (wire_name, member) in &mut surface.members {
                let name = member.get("name").and_then(Value::as_str).ok_or_else(|| {
                    ParseError::Message(format!(
                        "version map: {type_name} has a member descriptor without a name"
                    ))
                })?;
                let path = format!("{type_name}::{name}");
                let kind = match surface.kind.as_str() {
                    "enum" => SiteKind::Enumerator,
                    "bitmask" => SiteKind::BitmaskValue,
                    "bitset" => SiteKind::Bitfield,
                    _ => SiteKind::Member,
                };
                let id = self
                    .identity(
                        DeclarationQuery {
                            path: &path,
                            kind,
                            wire_name: Some(wire_name),
                            parameter_binding: None,
                        },
                        version,
                    )?
                    .token();
                member.insert("declaration_id".into(), Value::String(id));
            }
        }
        Ok(())
    }

    /// Attaches operation and request/response parameter identities.
    pub(super) fn stamp_operations(
        &self,
        operations: &mut BTreeMap<String, OperationSurface>,
        version: VersionId,
    ) -> ParserResult<()> {
        for (key, surface) in operations {
            let (interface, operation) = key.rsplit_once('.').ok_or_else(|| {
                ParseError::Message(format!("version map: invalid operation key {key}"))
            })?;
            let source = surface.source;
            let parameter_resolver = surface.parameter_resolver.as_deref();
            let origin = source.origin(operation).ok_or_else(|| {
                ParseError::Message(format!(
                    "version map: generated operation {key} has no source attribute name"
                ))
            })?;
            let path = format!("{interface}::{origin}");
            let kind = if source == OperationSource::Method {
                SiteKind::Operation
            } else {
                SiteKind::Attribute
            };
            surface.descriptor.insert(
                "declaration_id".into(),
                Value::String(
                    self.identity(
                        DeclarationQuery {
                            path: &path,
                            kind,
                            wire_name: None,
                            parameter_binding: None,
                        },
                        version,
                    )?
                    .token(),
                ),
            );
            for parameter in surface.params.values_mut() {
                let name = parameter
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ParseError::Message(format!(
                            "version map: operation {key} has a parameter without a name"
                        ))
                    })?;
                let parameter_path = if source == OperationSource::Method {
                    format!("{path}::{name}")
                } else {
                    path.clone()
                };
                let wire_name = parameter
                    .get("wire_name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ParseError::Message(format!(
                            "version map: operation {key} has a parameter without a wire name"
                        ))
                    })?;
                let location = parameter
                    .get("location")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ParseError::Message(format!(
                            "version map: operation {key} has a parameter without a location"
                        ))
                    })?;
                let query = DeclarationQuery {
                    path: &parameter_path,
                    kind: if source == OperationSource::Method {
                        SiteKind::Parameter
                    } else {
                        SiteKind::Attribute
                    },
                    wire_name: (source == OperationSource::Method).then_some(wire_name),
                    parameter_binding: parameter_resolver
                        .filter(|_| source == OperationSource::Method)
                        .map(|resolver| (resolver, location)),
                };
                let declaration = self.identity(query, version)?;
                if !parameter.contains_key("optional") {
                    let optional = if let (Some(param_dcl), Some(resolver)) =
                        (&declaration.parameter, parameter_resolver)
                    {
                        resolver
                            .request(param_dcl)
                            .map_err(|reason| {
                                ParseError::Message(format!(
                                    "version map: operation {key}: {reason}"
                                ))
                            })?
                            .is_some_and(|param| param.optional)
                    } else {
                        false
                    };
                    parameter.insert("optional".into(), Value::Bool(optional));
                }
                parameter.insert("declaration_id".into(), Value::String(declaration.token()));
            }
            if source == OperationSource::Method {
                if let Some(resolver) = parameter_resolver {
                    if let Some(parameters) = self.response_parameters(&path, resolver, version)? {
                        surface
                            .descriptor
                            .insert("response_parameters".into(), parameters);
                    }
                }
            }
        }
        Ok(())
    }

    fn response_parameters(
        &self,
        operation: &str,
        resolver: &dyn ParameterBindingResolver,
        version: VersionId,
    ) -> ParserResult<Option<Value>> {
        let prefix = format!("{operation}::");
        let mut parameters: BTreeMap<String, Vec<(usize, Value)>> = BTreeMap::new();
        for (path, declarations) in self.declarations.range(prefix.clone()..) {
            if !path.starts_with(&prefix) {
                break;
            }
            for declaration in declarations {
                if !declaration.availability.contains(version)
                    || declaration.kind != SiteKind::Parameter
                {
                    continue;
                }
                let Some(source) = &declaration.parameter else {
                    continue;
                };
                let Some(binding) = resolver.response(source).map_err(|reason| {
                    ParseError::Message(format!("version map: {path}: {reason}"))
                })?
                else {
                    continue;
                };
                let location = binding.location.as_str();
                let key = format!("{location}:{}", binding.wire_name);
                let descriptor = serde_json::json!({
                    "declaration_id": declaration.token(),
                    "name": binding.name,
                    "location": location,
                    "wire_name": binding.wire_name,
                });
                parameters
                    .entry(key)
                    .or_default()
                    .push((declaration.id, descriptor));
            }
        }
        if parameters.is_empty() {
            return Ok(None);
        }
        let parameters = parameters
            .into_iter()
            .map(|(key, mut declarations)| {
                declarations.sort_by_key(|(id, _)| *id);
                (
                    key,
                    Value::Array(
                        declarations
                            .into_iter()
                            .map(|(_, descriptor)| descriptor)
                            .collect(),
                    ),
                )
            })
            .collect();
        Ok(Some(Value::Object(parameters)))
    }

    fn identity(
        &self,
        query: DeclarationQuery<'_>,
        version: VersionId,
    ) -> ParserResult<&Declaration> {
        let mut matched = None;
        for declaration in self.declarations.get(query.path).into_iter().flatten() {
            if !declaration.availability.contains(version) || !declaration.matches(&query)? {
                continue;
            }
            if matched.is_some() {
                return Err(ParseError::Message(format!(
                    "version map: source identity for {} is ambiguous in version {}",
                    query.path,
                    version.index()
                )));
            }
            matched = Some(declaration);
        }
        matched.ok_or_else(|| {
            ParseError::Message(format!(
                "version map: source identity for {} is missing in version {}",
                query.path,
                version.index()
            ))
        })
    }
}

impl VersionVisitor for SourceDeclarations<'_> {
    fn enter(&mut self, site: &Site<'_>, parent: Availability) -> ParserResult<Availability> {
        let own = availability(site, parent, self.timeline)?;
        if site.kind == SiteKind::Type {
            self.owners
                .insert(site.path.clone(), site.annotations.to_vec());
        }
        if matches!(
            site.kind,
            SiteKind::Member
                | SiteKind::Enumerator
                | SiteKind::BitmaskValue
                | SiteKind::Bitfield
                | SiteKind::Parameter
                | SiteKind::Operation
                | SiteKind::Attribute
        ) {
            let names = site
                .path
                .strip_prefix(&format!("{}::", site.parent_path))
                .unwrap_or(&site.path);
            for name in names.split(", ") {
                let id = self.next_id;
                self.next_id += 1;
                if matches!(
                    site.kind,
                    SiteKind::Member
                        | SiteKind::Enumerator
                        | SiteKind::BitmaskValue
                        | SiteKind::Parameter
                ) && is_skipped(site.annotations)
                {
                    continue;
                }
                let path = if site.parent_path.is_empty() {
                    name.to_string()
                } else {
                    format!("{}::{name}", site.parent_path)
                };
                let annotations = self
                    .owners
                    .get(&site.parent_path)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let wire_name = match site.kind {
                    SiteKind::Parameter => {
                        field_rename(site.annotations).unwrap_or_else(|| name.into())
                    }
                    SiteKind::Bitfield => name.into(),
                    _ => effective_wire_name(name, site.annotations, annotations),
                };
                self.declarations
                    .entry(path)
                    .or_default()
                    .push(Declaration {
                        id,
                        kind: site.kind,
                        parameter: site.parameter.cloned(),
                        availability: own,
                        wire_name,
                    });
            }
        }
        Ok(own)
    }
}
