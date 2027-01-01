use std::collections::HashSet;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::error::ParserResult;
use crate::hir;

use super::project::{return_field, rpc_method_name};
use super::semantics::{has_annotation, validate_attr_collision};
use super::{
    JsonRpcField, JsonRpcFieldSource, JsonRpcMethod, JsonRpcMethodKind, JsonRpcMethodSource,
    JsonRpcResponseKind, JsonRpcWatchMethod,
};

#[cfg(test)]
mod tests;

struct AttributeProjection<'a, 'b> {
    interface_name: &'a str,
    module_path: &'a [String],
    user_ops: &'a HashSet<&'b str>,
}

#[derive(Clone, Copy)]
struct AttributeShape<'a> {
    ty: &'a hir::TypeSpec,
    annotations: &'a [hir::Annotation],
}

pub(super) fn project_attr(
    attr: &hir::AttrDcl,
    interface_name: &str,
    module_path: &[String],
    user_ops: &HashSet<&str>,
) -> ParserResult<(Vec<JsonRpcMethod>, Vec<JsonRpcWatchMethod>)> {
    let projection = AttributeProjection {
        interface_name,
        module_path,
        user_ops,
    };
    match &attr.decl {
        hir::AttrDclInner::ReadonlyAttrSpec(spec) => projection.readonly(
            spec,
            AttributeShape {
                ty: &spec.ty,
                annotations: &attr.annotations,
            },
        ),
        hir::AttrDclInner::AttrSpec(spec) => projection.readwrite(
            spec,
            AttributeShape {
                ty: &spec.ty,
                annotations: &attr.annotations,
            },
        ),
    }
}

/// Collects all attribute-vs-operation naming collisions for `attr` into `bag`.
pub(super) fn collect_attr_diagnostics(
    attr: &hir::AttrDcl,
    interface_path: &str,
    user_ops: &HashSet<&str>,
    bag: &mut DiagnosticBag,
) {
    let is_stream = has_annotation(&attr.annotations, "server_stream");
    match &attr.decl {
        hir::AttrDclInner::ReadonlyAttrSpec(spec) => {
            for decl in readonly_names(spec) {
                let getter = format!("get_attribute_{decl}");
                let watch = format!("watch_attribute_{decl}");
                let candidates: Vec<&str> = if is_stream {
                    vec![getter.as_str(), watch.as_str()]
                } else {
                    vec![getter.as_str()]
                };
                if let Err(err) = validate_attr_collision(user_ops, &decl, &candidates) {
                    bag.push(
                        Diagnostic::error(DiagnosticCode::ProtocolError, 0..0, err.to_string())
                            .with_location(format!("{interface_path}::{decl}")),
                    );
                }
            }
        }
        hir::AttrDclInner::AttrSpec(spec) => {
            for decl in attr_names(spec) {
                let getter = format!("get_attribute_{decl}");
                let setter = format!("set_attribute_{decl}");
                let watch = format!("watch_attribute_{decl}");
                let candidates: Vec<&str> = if is_stream {
                    vec![getter.as_str(), setter.as_str(), watch.as_str()]
                } else {
                    vec![getter.as_str(), setter.as_str()]
                };
                if let Err(err) = validate_attr_collision(user_ops, &decl, &candidates) {
                    bag.push(
                        Diagnostic::error(DiagnosticCode::ProtocolError, 0..0, err.to_string())
                            .with_location(format!("{interface_path}::{decl}")),
                    );
                }
            }
        }
    }
}

impl AttributeProjection<'_, '_> {
    fn readonly(
        &self,
        spec: &hir::ReadonlyAttrSpec,
        shape: AttributeShape<'_>,
    ) -> ParserResult<(Vec<JsonRpcMethod>, Vec<JsonRpcWatchMethod>)> {
        let mut methods = Vec::new();
        let mut watch_methods = Vec::new();
        let is_stream = has_annotation(shape.annotations, "server_stream");
        for decl in readonly_names(spec) {
            let getter = format!("get_attribute_{decl}");
            let watch = format!("watch_attribute_{decl}");
            if is_stream {
                validate_attr_collision(self.user_ops, &decl, &[&getter, &watch])?;
            } else {
                validate_attr_collision(self.user_ops, &decl, &[&getter])?;
            }
            methods.push(self.getter(&getter, shape));
            if is_stream {
                methods.push(self.stream_source(&watch, shape));
                watch_methods.push(JsonRpcWatchMethod {
                    getter_name: getter,
                    stream_rpc_name: rpc_method_name(self.module_path, self.interface_name, &watch),
                    watch_name: watch,
                    item_ty: shape.ty.clone(),
                });
            }
        }
        Ok((methods, watch_methods))
    }

    fn readwrite(
        &self,
        spec: &hir::AttrSpec,
        shape: AttributeShape<'_>,
    ) -> ParserResult<(Vec<JsonRpcMethod>, Vec<JsonRpcWatchMethod>)> {
        let mut methods = Vec::new();
        let mut watch_methods = Vec::new();
        let is_stream = has_annotation(shape.annotations, "server_stream");
        for decl in attr_names(spec) {
            let getter = format!("get_attribute_{decl}");
            let setter = format!("set_attribute_{decl}");
            let watch = format!("watch_attribute_{decl}");
            if is_stream {
                validate_attr_collision(self.user_ops, &decl, &[&getter, &setter, &watch])?;
            } else {
                validate_attr_collision(self.user_ops, &decl, &[&getter, &setter])?;
            }
            methods.push(self.getter(&getter, shape));
            methods.push(self.setter(&decl, &setter, shape));
            if is_stream {
                methods.push(self.stream_source(&watch, shape));
                watch_methods.push(JsonRpcWatchMethod {
                    getter_name: getter,
                    stream_rpc_name: rpc_method_name(self.module_path, self.interface_name, &watch),
                    watch_name: watch,
                    item_ty: shape.ty.clone(),
                });
            }
        }
        Ok((methods, watch_methods))
    }

    fn getter(&self, getter: &str, shape: AttributeShape<'_>) -> JsonRpcMethod {
        JsonRpcMethod {
            source: JsonRpcMethodSource::AttributeGet,
            kind: JsonRpcMethodKind::Unary,
            name: getter.to_string(),
            rpc_name: rpc_method_name(self.module_path, self.interface_name, getter),
            annotations: shape.annotations.to_vec(),
            request_fields: Vec::new(),
            response_fields: vec![return_field(shape.ty)],
            response_kind: JsonRpcResponseKind::SingleReturn,
            stream_item: None,
        }
    }

    fn setter(&self, field_name: &str, setter: &str, shape: AttributeShape<'_>) -> JsonRpcMethod {
        JsonRpcMethod {
            source: JsonRpcMethodSource::AttributeSet,
            kind: JsonRpcMethodKind::Unary,
            name: setter.to_string(),
            rpc_name: rpc_method_name(self.module_path, self.interface_name, setter),
            annotations: shape.annotations.to_vec(),
            request_fields: vec![JsonRpcField {
                name: field_name.to_string(),
                wire_name: field_name.to_string(),
                ty: shape.ty.clone(),
                annotations: shape.annotations.to_vec(),
                required: true,
                source: JsonRpcFieldSource::Param,
            }],
            response_fields: Vec::new(),
            response_kind: JsonRpcResponseKind::Empty,
            stream_item: None,
        }
    }

    fn stream_source(&self, name: &str, shape: AttributeShape<'_>) -> JsonRpcMethod {
        JsonRpcMethod {
            source: JsonRpcMethodSource::AttributeStreamSource,
            kind: JsonRpcMethodKind::StreamSource,
            name: name.to_string(),
            rpc_name: rpc_method_name(self.module_path, self.interface_name, name),
            annotations: shape.annotations.to_vec(),
            request_fields: Vec::new(),
            response_fields: Vec::new(),
            response_kind: JsonRpcResponseKind::Empty,
            stream_item: Some(shape.ty.clone()),
        }
    }
}

fn readonly_names(spec: &hir::ReadonlyAttrSpec) -> Vec<String> {
    spec.declarator
        .declarators()
        .iter()
        .map(|decl| decl.0.clone())
        .collect()
}

fn attr_names(spec: &hir::AttrSpec) -> Vec<String> {
    match &spec.declarator {
        hir::AttrDeclarator::SimpleDeclarator(values) => {
            values.iter().map(|value| value.0.clone()).collect()
        }
        hir::AttrDeclarator::WithRaises { declarator, .. } => vec![declarator.0.clone()],
    }
}
