use std::collections::HashSet;
use std::convert::Infallible;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::error::ParserResult;
use crate::hir;

use super::attr::{collect_attr_diagnostics, project_attr};
use super::semantics::{has_optional_annotation, param_is_input, param_is_output, stream_kind};
use super::{
    JsonRpcDocumentMeta, JsonRpcField, JsonRpcFieldSource, JsonRpcHirDocument, JsonRpcInterface,
    JsonRpcMethod, JsonRpcMethodKind, JsonRpcMethodSource, JsonRpcResponseKind,
};

#[cfg(test)]
mod tests;

/// Projects a lowered IDL specification into a [`JsonRpcHirDocument`].
pub fn project(spec: &hir::Specification) -> ParserResult<JsonRpcHirDocument> {
    let mut document = JsonRpcDocumentMeta::default();
    let mut interfaces = Vec::new();
    visit_definitions(
        &spec.0,
        &mut Vec::new(),
        &mut |pragma| match pragma {
            hir::Pragma::XidlcPackage(value) if !value.is_empty() => {
                document.package = Some(hir::trim_pragma_value(value));
            }
            hir::Pragma::XidlcVersion(value) if !value.is_empty() => {
                document.version = Some(hir::trim_pragma_value(value));
            }
            _ => {}
        },
        &mut |interface, path| {
            if matches!(interface.decl, hir::InterfaceDclInner::InterfaceDef(_)) {
                interfaces.push(project_interface(interface, path)?);
            }
            Ok::<(), crate::error::ParseError>(())
        },
    )?;
    Ok(JsonRpcHirDocument {
        spec: spec.clone(),
        document,
        interfaces,
    })
}

/// Collects all JSON-RPC protocol diagnostics across `spec` into `bag`.
pub fn collect_diagnostics(spec: &hir::Specification, bag: &mut DiagnosticBag) {
    if let Err(never) = visit_definitions(
        &spec.0,
        &mut Vec::new(),
        &mut |_| {},
        &mut |interface, path| {
            collect_interface_diagnostics(interface, path, bag);
            Ok::<(), Infallible>(())
        },
    ) {
        match never {}
    }
}

fn collect_interface_diagnostics(
    interface: &hir::InterfaceDcl,
    module_path: &[String],
    bag: &mut DiagnosticBag,
) {
    let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
        return;
    };
    let iface_path = module_path
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(def.header.ident.as_str()))
        .collect::<Vec<_>>()
        .join("::");
    let user_ops = collect_user_ops(def);
    let Some(body) = &def.interface_body else {
        return;
    };
    for export in &body.0 {
        match export {
            hir::Export::OpDcl(op) => {
                if let Err(err) = stream_kind(&op.annotations) {
                    bag.push(
                        Diagnostic::error(DiagnosticCode::ProtocolError, 0..0, err.to_string())
                            .with_location(format!("{iface_path}::{}", op.ident)),
                    );
                }
            }
            hir::Export::AttrDcl(attr) => {
                collect_attr_diagnostics(attr, &iface_path, &user_ops, bag);
            }
            _ => {}
        }
    }
}

fn visit_definitions<E>(
    defs: &[hir::Definition],
    module_path: &mut Vec<String>,
    visit_pragma: &mut impl FnMut(&hir::Pragma),
    visit_interface: &mut impl FnMut(&hir::InterfaceDcl, &[String]) -> Result<(), E>,
) -> Result<(), E> {
    for def in defs {
        match def {
            hir::Definition::ModuleDcl(module) => {
                module_path.push(module.ident.clone());
                let result = visit_definitions(
                    &module.definition,
                    module_path,
                    visit_pragma,
                    visit_interface,
                );
                module_path.pop();
                result?;
            }
            hir::Definition::Pragma(pragma) => visit_pragma(pragma),
            hir::Definition::InterfaceDcl(interface) => {
                visit_interface(interface, module_path)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn project_interface(
    interface: &hir::InterfaceDcl,
    module_path: &[String],
) -> ParserResult<JsonRpcInterface> {
    let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
        return Ok(JsonRpcInterface {
            ident: match &interface.decl {
                hir::InterfaceDclInner::InterfaceForwardDcl(forward) => forward.ident.clone(),
                hir::InterfaceDclInner::InterfaceDef(def) => def.header.ident.clone(),
            },
            module_path: module_path.to_vec(),
            annotations: interface.annotations.clone(),
            methods: Vec::new(),
            watch_methods: Vec::new(),
        });
    };
    let user_ops = collect_user_ops(def);
    let mut methods = Vec::new();
    let mut watch_methods = Vec::new();

    if let Some(body) = &def.interface_body {
        for export in &body.0 {
            match export {
                hir::Export::OpDcl(op) => {
                    methods.push(project_op(op, &def.header.ident, module_path)?)
                }
                hir::Export::AttrDcl(attr) => {
                    let (attr_methods, attr_watches) =
                        project_attr(attr, &def.header.ident, module_path, &user_ops)?;
                    methods.extend(attr_methods);
                    watch_methods.extend(attr_watches);
                }
                _ => {}
            }
        }
    }

    Ok(JsonRpcInterface {
        ident: def.header.ident.clone(),
        module_path: module_path.to_vec(),
        annotations: interface.annotations.clone(),
        methods,
        watch_methods,
    })
}

fn collect_user_ops(def: &hir::InterfaceDef) -> HashSet<&str> {
    let mut out = HashSet::new();
    if let Some(body) = &def.interface_body {
        for export in &body.0 {
            if let hir::Export::OpDcl(op) = export {
                out.insert(op.ident.as_str());
            }
        }
    }
    out
}

fn project_op(
    op: &hir::OpDcl,
    interface_name: &str,
    module_path: &[String],
) -> ParserResult<JsonRpcMethod> {
    let params = op
        .parameter
        .as_ref()
        .map(|value| value.0.as_slice())
        .unwrap_or(&[]);
    let kind = stream_kind(&op.annotations)?.unwrap_or(JsonRpcMethodKind::Unary);
    let resp_fields = response_fields(op, params);
    let resp_kind = response_kind(op, params);
    let stream_item = match (kind, resp_kind) {
        (JsonRpcMethodKind::ServerStream, JsonRpcResponseKind::SingleReturn) => {
            resp_fields.first().map(|field| field.ty.clone())
        }
        _ => None,
    };
    Ok(JsonRpcMethod {
        source: JsonRpcMethodSource::Operation,
        kind,
        name: op.ident.clone(),
        rpc_name: rpc_method_name(module_path, interface_name, &op.ident),
        annotations: op.annotations.clone(),
        request_fields: request_fields(params),
        response_fields: resp_fields,
        response_kind: resp_kind,
        stream_item,
    })
}

fn request_fields(params: &[hir::ParamDcl]) -> Vec<JsonRpcField> {
    params
        .iter()
        .filter(|param| param_is_input(param.attr.as_ref()))
        .map(param_field)
        .collect()
}

fn response_fields(op: &hir::OpDcl, params: &[hir::ParamDcl]) -> Vec<JsonRpcField> {
    let mut out = Vec::new();
    if let hir::OpTypeSpec::TypeSpec(ty) = &op.ty {
        out.push(return_field(ty));
    }
    out.extend(
        params
            .iter()
            .filter(|param| param_is_output(param.attr.as_ref()))
            .map(param_field),
    );
    out
}

fn response_kind(op: &hir::OpDcl, params: &[hir::ParamDcl]) -> JsonRpcResponseKind {
    let has_return = matches!(op.ty, hir::OpTypeSpec::TypeSpec(_));
    match (has_return, response_fields(op, params).len()) {
        (_, 0) => JsonRpcResponseKind::Empty,
        (true, 1) => JsonRpcResponseKind::SingleReturn,
        (false, 1) => JsonRpcResponseKind::SingleOutput,
        _ => JsonRpcResponseKind::MultiOutput,
    }
}

fn param_field(param: &hir::ParamDcl) -> JsonRpcField {
    let name = param.declarator.0.clone();
    JsonRpcField {
        name: name.clone(),
        wire_name: name,
        ty: param.ty.clone(),
        annotations: param.annotations.clone(),
        required: !has_optional_annotation(&param.annotations),
        source: JsonRpcFieldSource::Param,
    }
}

pub(super) fn return_field(ty: &hir::TypeSpec) -> JsonRpcField {
    JsonRpcField {
        name: "return".to_string(),
        wire_name: "return".to_string(),
        ty: ty.clone(),
        annotations: Vec::new(),
        required: true,
        source: JsonRpcFieldSource::Return,
    }
}

pub(super) fn rpc_method_name(
    module_path: &[String],
    interface_name: &str,
    method_name: &str,
) -> String {
    let mut parts = module_path.to_vec();
    parts.push(interface_name.to_string());
    parts.push(method_name.to_string());
    parts.join(".")
}
