use super::*;
use crate::hir::{
    Annotation, InterfaceBody, InterfaceDcl, InterfaceDclInner, InterfaceDef, InterfaceHeader,
    OpDcl, OpTypeSpec, ParamAttribute, ParamDcl, ParameterDcls, SimpleDeclarator, Specification,
    StringType, TypeSpec,
};

fn string_ty() -> TypeSpec {
    TypeSpec::StringType(StringType { bound: None })
}

fn param(name: &str, attr: Option<&str>) -> ParamDcl {
    ParamDcl {
        constraints: None,
        annotations: Vec::new(),
        attr: attr.map(|value| ParamAttribute(value.to_string())),
        ty: string_ty(),
        declarator: SimpleDeclarator(name.to_string()),
    }
}

#[test]
fn project_helpers_cover_request_response_and_interface_collection() {
    let op = OpDcl {
        annotations: vec![Annotation::Builtin {
            name: "server_stream".to_string(),
            params: None,
        }],
        ty: OpTypeSpec::TypeSpec(string_ty()),
        ident: "watch".to_string(),
        parameter: Some(ParameterDcls(vec![
            param("id", None),
            param("etag", Some("out")),
            param("both", Some("inout")),
        ])),
        raises: None,
    };
    let params = op.parameter.as_ref().unwrap().0.as_slice();
    let req_names: Vec<_> = request_fields(params).into_iter().map(|f| f.name).collect();
    assert_eq!(req_names, ["id", "both"]);
    let resp_fields: Vec<_> = response_fields(&op, params)
        .into_iter()
        .map(|f| (f.name, f.source))
        .collect();
    assert_eq!(
        resp_fields,
        [
            ("return".to_string(), JsonRpcFieldSource::Return),
            ("etag".to_string(), JsonRpcFieldSource::Param),
            ("both".to_string(), JsonRpcFieldSource::Param),
        ]
    );
    assert_eq!(response_kind(&op, params), JsonRpcResponseKind::MultiOutput);

    let interface = InterfaceDcl {
        annotations: Vec::new(),
        decl: InterfaceDclInner::InterfaceDef(InterfaceDef {
            header: InterfaceHeader {
                ident: "CityApi".to_string(),
                parent: None,
            },
            interface_body: Some(InterfaceBody(vec![crate::hir::Export::OpDcl(op)])),
        }),
    };
    let spec = Specification(vec![crate::hir::Definition::InterfaceDcl(interface)]);
    let doc = project(&spec).expect("project");
    assert_eq!(doc.interfaces.len(), 1);
    assert_eq!(
        doc.interfaces[0].methods[0].kind,
        JsonRpcMethodKind::ServerStream
    );

    let forward = InterfaceDcl {
        annotations: Vec::new(),
        decl: InterfaceDclInner::InterfaceForwardDcl(crate::hir::InterfaceForwardDcl {
            ident: "ForwardOnly".to_string(),
        }),
    };
    let projected = project_interface(&forward, &["api".to_string()]).expect("forward");
    assert_eq!(projected.ident, "ForwardOnly");
    assert!(projected.methods.is_empty());

    let forward_only_doc = project(&Specification(vec![crate::hir::Definition::InterfaceDcl(
        forward,
    )]))
    .expect("project forward only");
    assert!(forward_only_doc.interfaces.is_empty());

    let ping_op = OpDcl {
        annotations: Vec::new(),
        ty: OpTypeSpec::Void,
        ident: "ping".to_string(),
        parameter: None,
        raises: None,
    };
    let forward_and_def = Specification(vec![
        crate::hir::Definition::InterfaceDcl(InterfaceDcl {
            annotations: Vec::new(),
            decl: InterfaceDclInner::InterfaceForwardDcl(crate::hir::InterfaceForwardDcl {
                ident: "CityApi".to_string(),
            }),
        }),
        crate::hir::Definition::InterfaceDcl(InterfaceDcl {
            annotations: Vec::new(),
            decl: InterfaceDclInner::InterfaceDef(InterfaceDef {
                header: InterfaceHeader {
                    ident: "CityApi".to_string(),
                    parent: None,
                },
                interface_body: Some(InterfaceBody(vec![crate::hir::Export::OpDcl(ping_op)])),
            }),
        }),
    ]);
    let projected_doc = project(&forward_and_def).expect("project forward + def");
    assert_eq!(projected_doc.interfaces.len(), 1);
    assert_eq!(projected_doc.interfaces[0].ident, "CityApi");
    assert_eq!(projected_doc.interfaces[0].methods.len(), 1);
    assert_eq!(projected_doc.interfaces[0].methods[0].name, "ping");
}

#[test]
fn project_extracts_document_metadata_and_deserializes_legacy_json() {
    let spec = Specification(vec![
        crate::hir::Definition::Pragma(crate::hir::Pragma::XidlcPackage("demo.rpc".to_string())),
        crate::hir::Definition::Pragma(crate::hir::Pragma::XidlcVersion("= \"1.2.0\"".to_string())),
    ]);
    let doc = project(&spec).expect("project document metadata");
    assert_eq!(doc.document.package.as_deref(), Some("demo.rpc"));
    assert_eq!(doc.document.version.as_deref(), Some("1.2.0"));

    let legacy = serde_json::json!({
        "spec": [],
        "interfaces": []
    });
    let restored: JsonRpcHirDocument =
        serde_json::from_value(legacy).expect("legacy json without document field");
    assert_eq!(restored.document, JsonRpcDocumentMeta::default());
}
