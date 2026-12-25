use crate::hir;
use convert_case::{Case, Casing};

use super::mapping;
use super::route::{attribute_path, default_path, operation_id, readonly_attr_names};
use super::semantics::effective_deprecated;
use super::semantics::{
    DeprecatedInfo, HttpSecurityProfile, HttpStreamCodec, HttpStreamConfig, HttpStreamKind,
    effective_cors, effective_security_with_origin, has_annotation, validate_http_annotations,
};
use super::{
    HttpMethod, HttpOperation, HttpOperationMeta, HttpOperationSignature, HttpOperationSource,
    HttpParam, HttpParamKind, HttpRoute, HttpSignatureParam, HttpSignatureParamAnnotation,
    HttpSignatureParamDirection,
};
use crate::error::{ParseError, ParserResult};

#[cfg(test)]
mod tests;

struct AttributeProjection<'a> {
    interface_name: &'a str,
    module_path: &'a [String],
    security: Option<HttpSecurityProfile>,
    deprecated: Option<DeprecatedInfo>,
    emit_watch: bool,
}

#[derive(Clone, Copy)]
struct AttributeTarget<'a> {
    ty: &'a hir::TypeSpec,
    annotations: &'a [hir::Annotation],
}

impl AttributeProjection<'_> {
    fn project(&self, attr: &hir::AttrDcl) -> Vec<HttpOperation> {
        let target = AttributeTarget {
            ty: match &attr.decl {
                hir::AttrDclInner::ReadonlyAttrSpec(spec) => &spec.ty,
                hir::AttrDclInner::AttrSpec(spec) => &spec.ty,
            },
            annotations: &attr.annotations,
        };
        let mut operations = Vec::new();
        match &attr.decl {
            hir::AttrDclInner::ReadonlyAttrSpec(spec) => {
                for raw_name in readonly_attr_names(spec) {
                    operations.push(self.get(&raw_name, target));
                    if self.emit_watch {
                        operations.push(self.watch(&raw_name, target));
                    }
                }
            }
            hir::AttrDclInner::AttrSpec(spec) => match &spec.declarator {
                hir::AttrDeclarator::SimpleDeclarator(values) => {
                    for decl in values {
                        operations.extend(self.rw_operations(&decl.0, target));
                    }
                }
                hir::AttrDeclarator::WithRaises { declarator, .. } => {
                    operations.extend(self.rw_operations(&declarator.0, target));
                }
            },
        }
        operations
    }

    fn rw_operations(&self, raw_name: &str, attr: AttributeTarget<'_>) -> Vec<HttpOperation> {
        let mut ops = vec![self.get(raw_name, attr), self.set(raw_name, attr)];
        if self.emit_watch {
            ops.push(self.watch(raw_name, attr));
        }
        ops
    }

    fn get(&self, raw_name: &str, attr: AttributeTarget<'_>) -> HttpOperation {
        let name = format!("get_attribute_{raw_name}");
        let signature = HttpOperationSignature {
            params: Vec::new(),
            return_type: Some(attr.ty.clone()),
        };
        base_attribute_operation(AttributeOperationArgs {
            interface_name: self.interface_name,
            module_path: self.module_path,
            annotations: attr.annotations,
            name: &name,
            source: HttpOperationSource::AttributeGet,
            method: HttpMethod::Get,
            routes: vec![HttpRoute {
                path: attribute_path(raw_name),
                path_params: Vec::new(),
                query_params: Vec::new(),
            }],
            stream: HttpStreamConfig {
                kind: None,
                codec: HttpStreamCodec::Ndjson,
            },
            security: self.security.clone(),
            deprecated: self.deprecated.clone(),
            request_params: Vec::new(),
            response_params: Vec::new(),
            return_type: Some(attr.ty.clone()),
            signature,
        })
    }

    fn set(&self, raw_name: &str, attr: AttributeTarget<'_>) -> HttpOperation {
        let name = format!("set_attribute_{raw_name}");
        let param_name = raw_name.to_case(Case::Snake);
        let value = HttpParam {
            name: param_name.clone(),
            wire_name: raw_name.to_string(),
            ty: attr.ty.clone(),
            kind: HttpParamKind::Body,
            optional: false,
            flatten: false,
        };
        let signature = HttpOperationSignature {
            params: vec![HttpSignatureParam {
                doc: None,
                name: param_name,
                ty: attr.ty.clone(),
                direction: HttpSignatureParamDirection::In,
                is_optional: false,
                is_flatten: false,
                annotations: vec![HttpSignatureParamAnnotation::Body],
                constraints: None,
                deprecated: None,
            }],
            return_type: None,
        };
        base_attribute_operation(AttributeOperationArgs {
            interface_name: self.interface_name,
            module_path: self.module_path,
            annotations: attr.annotations,
            name: &name,
            source: HttpOperationSource::AttributeSet,
            method: HttpMethod::Post,
            routes: vec![HttpRoute {
                path: attribute_path(raw_name),
                path_params: Vec::new(),
                query_params: Vec::new(),
            }],
            stream: HttpStreamConfig {
                kind: None,
                codec: HttpStreamCodec::Ndjson,
            },
            security: self.security.clone(),
            deprecated: self.deprecated.clone(),
            request_params: vec![value],
            response_params: Vec::new(),
            return_type: None,
            signature,
        })
    }

    fn watch(&self, raw_name: &str, attr: AttributeTarget<'_>) -> HttpOperation {
        let name = format!("watch_attribute_{raw_name}");
        let signature = HttpOperationSignature {
            params: Vec::new(),
            return_type: Some(attr.ty.clone()),
        };
        base_attribute_operation(AttributeOperationArgs {
            interface_name: self.interface_name,
            module_path: self.module_path,
            annotations: attr.annotations,
            name: &name,
            source: HttpOperationSource::AttributeWatch,
            method: HttpMethod::Get,
            routes: vec![HttpRoute {
                path: default_path(self.module_path, self.interface_name, &name),
                path_params: Vec::new(),
                query_params: Vec::new(),
            }],
            stream: HttpStreamConfig {
                kind: Some(HttpStreamKind::Server),
                codec: HttpStreamCodec::Sse,
            },
            security: self.security.clone(),
            deprecated: self.deprecated.clone(),
            request_params: Vec::new(),
            response_params: Vec::new(),
            return_type: Some(attr.ty.clone()),
            signature,
        })
    }
}

fn base_attribute_operation(args: AttributeOperationArgs<'_>) -> HttpOperation {
    let AttributeOperationArgs {
        interface_name,
        module_path,
        annotations,
        name,
        source,
        method,
        routes,
        stream,
        security,
        deprecated,
        request_params,
        response_params,
        return_type,
        signature,
    } = args;

    let http = mapping::build_http_mapping(mapping::HttpMappingInput {
        method,
        stream: &stream,
        request_content_type: None,
        response_content_type: None,
        request_params: &request_params,
        response_params: &response_params,
        return_type: &return_type,
    });

    HttpOperation {
        meta: HttpOperationMeta {
            doc: None,
            annotations: annotations.to_vec(),
            name: name.to_string(),
            operation_id: operation_id(module_path, interface_name, name),
            publication: super::HttpOperationPublication::Path,
            source,
            method,
            routes,
            stream,
            cors: None,
            security,
            basic_auth_realm: None,
            deprecated,
            upgrade_protocol: None,
            upgrade_mode: None,
            websocket: None,
            raises: Vec::new(),
        },
        signature,
        http,
    }
}

struct AttributeOperationArgs<'a> {
    interface_name: &'a str,
    module_path: &'a [String],
    annotations: &'a [hir::Annotation],
    name: &'a str,
    source: HttpOperationSource,
    method: HttpMethod,
    routes: Vec<HttpRoute>,
    stream: HttpStreamConfig,
    security: Option<HttpSecurityProfile>,
    deprecated: Option<DeprecatedInfo>,
    request_params: Vec<HttpParam>,
    response_params: Vec<HttpParam>,
    return_type: Option<hir::TypeSpec>,
    signature: HttpOperationSignature,
}

pub(super) fn project_attribute_group(
    interface_name: &str,
    module_path: &[String],
    interface_annotations: &[hir::Annotation],
    attr: &hir::AttrDcl,
) -> ParserResult<Vec<HttpOperation>> {
    validate_http_annotations(
        &format!("attribute in interface '{interface_name}'"),
        &attr.annotations,
    )
    .map_err(ParseError::Message)?;
    if has_annotation(&attr.annotations, "cors") {
        return Err(ParseError::Message(format!(
            "attribute in interface '{interface_name}': @cors is only supported on interfaces and methods"
        )));
    }
    let cors = effective_cors(interface_annotations, &[]).map_err(ParseError::Message)?;
    let deprecated = effective_deprecated(&[&attr.annotations, interface_annotations])
        .map_err(ParseError::Message)?;
    let security = effective_security_with_origin(interface_annotations, &attr.annotations)
        .map_err(ParseError::Message)?;
    let mut operations = AttributeProjection {
        interface_name,
        module_path,
        security,
        deprecated,
        emit_watch: has_annotation(&attr.annotations, "server_stream"),
    }
    .project(attr);
    let doc = hir::Annotation::documentation(&attr.annotations);
    for operation in &mut operations {
        operation.meta.doc.clone_from(&doc);
        operation.meta.cors = cors.clone();
        operation.meta.publication =
            super::HttpOperationPublication::from_annotations(interface_annotations, &[]);
    }
    Ok(operations)
}
