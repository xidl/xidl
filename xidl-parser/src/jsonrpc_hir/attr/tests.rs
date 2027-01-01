use super::*;
use crate::hir::{
    AttrDcl, AttrDclInner, AttrDeclarator, AttrSpec, ReadonlyAttrDeclarator, ReadonlyAttrSpec,
    SimpleDeclarator, StringType, TypeSpec,
};

fn string_ty() -> TypeSpec {
    TypeSpec::StringType(StringType { bound: None })
}

#[test]
fn project_attr_covers_readonly_readwrite_and_stream_watch_paths() {
    let readonly = AttrDcl {
        annotations: vec![crate::hir::Annotation::Builtin {
            name: "server_stream".to_string(),
            params: None,
        }],
        decl: AttrDclInner::ReadonlyAttrSpec(ReadonlyAttrSpec {
            ty: string_ty(),
            declarator: ReadonlyAttrDeclarator::SimpleDeclarator(vec![SimpleDeclarator(
                "status".to_string(),
            )]),
        }),
    };
    let (methods, watches) = project_attr(
        &readonly,
        "DeviceApi",
        &["iot".to_string()],
        &std::collections::HashSet::new(),
    )
    .expect("readonly");
    assert_eq!(methods.len(), 2);
    assert_eq!(watches.len(), 1);
    assert_eq!(methods[0].source, JsonRpcMethodSource::AttributeGet);
    assert_eq!(methods[0].name, "get_attribute_status");
    assert_eq!(methods[0].rpc_name, "iot.DeviceApi.get_attribute_status");
    assert_eq!(methods[1].kind, JsonRpcMethodKind::StreamSource);
    assert_eq!(methods[1].name, "watch_attribute_status");
    assert_eq!(methods[1].rpc_name, "iot.DeviceApi.watch_attribute_status");
    assert!(matches!(
        methods[1].stream_item,
        Some(TypeSpec::StringType(StringType { bound: None }))
    ));
    assert_eq!(watches[0].getter_name, "get_attribute_status");
    assert_eq!(watches[0].watch_name, "watch_attribute_status");
    assert_eq!(
        watches[0].stream_rpc_name,
        "iot.DeviceApi.watch_attribute_status"
    );

    let readwrite = AttrDcl {
        annotations: Vec::new(),
        decl: AttrDclInner::AttrSpec(AttrSpec {
            ty: string_ty(),
            declarator: AttrDeclarator::WithRaises {
                declarator: SimpleDeclarator("mode".to_string()),
                raises: crate::hir::AttrRaisesExpr::SetExcepExpr(crate::hir::SetExcepExpr {
                    expr: crate::hir::ExceptionList(Vec::new()),
                }),
            },
        }),
    };
    let (methods, watches) = project_attr(
        &readwrite,
        "DeviceApi",
        &[],
        &std::collections::HashSet::new(),
    )
    .expect("readwrite");
    assert_eq!(methods.len(), 2);
    assert!(watches.is_empty());
    assert_eq!(methods[0].name, "get_attribute_mode");
    assert_eq!(methods[1].name, "set_attribute_mode");
    assert_eq!(methods[1].request_fields[0].name, "mode");
    assert_eq!(methods[1].response_kind, JsonRpcResponseKind::Empty);

    // Non-stream attribute must NOT collide with a user op named `watch_attribute_mode`.
    let non_stream_ops = std::collections::HashSet::from(["watch_attribute_mode"]);
    assert!(project_attr(&readwrite, "DeviceApi", &[], &non_stream_ops).is_ok());

    let multi = AttrDcl {
        annotations: vec![crate::hir::Annotation::Builtin {
            name: "server_stream".to_string(),
            params: None,
        }],
        decl: AttrDclInner::AttrSpec(AttrSpec {
            ty: string_ty(),
            declarator: AttrDeclarator::SimpleDeclarator(vec![
                SimpleDeclarator("temperature".to_string()),
                SimpleDeclarator("pressure".to_string()),
            ]),
        }),
    };
    let (methods, watches) = project_attr(
        &multi,
        "DeviceApi",
        &["api".to_string()],
        &std::collections::HashSet::new(),
    )
    .expect("multi attr");
    assert_eq!(methods.len(), 6);
    assert_eq!(watches.len(), 2);
    assert_eq!(methods[0].name, "get_attribute_temperature");
    assert_eq!(methods[1].name, "set_attribute_temperature");
    assert_eq!(methods[2].name, "watch_attribute_temperature");
    assert_eq!(
        methods[2].source,
        JsonRpcMethodSource::AttributeStreamSource
    );
    assert_eq!(methods[3].name, "get_attribute_pressure");
    assert_eq!(methods[4].name, "set_attribute_pressure");
    assert_eq!(methods[5].name, "watch_attribute_pressure");
    assert_eq!(methods[0].response_fields[0].name, "return");
    assert_eq!(watches[0].getter_name, "get_attribute_temperature");
    assert_eq!(watches[0].watch_name, "watch_attribute_temperature");
    assert_eq!(
        watches[0].stream_rpc_name,
        "api.DeviceApi.watch_attribute_temperature"
    );
    assert_eq!(watches[1].getter_name, "get_attribute_pressure");
    assert_eq!(watches[1].watch_name, "watch_attribute_pressure");
    assert_eq!(
        watches[1].stream_rpc_name,
        "api.DeviceApi.watch_attribute_pressure"
    );

    let colliding_ops = std::collections::HashSet::from(["watch_attribute_status"]);
    let err = project_attr(&readonly, "DeviceApi", &[], &colliding_ops)
        .expect_err("readonly @server_stream attribute must reject watch_attribute collision");
    assert!(matches!(
        &err,
        crate::error::ParseError::Message(msg)
            if msg.contains("`status`")
                && msg.contains("conflicts with user-defined operation")
                && msg.contains("watch_attribute_status")
    ));

    for conflicting in [
        "get_attribute_temperature",
        "set_attribute_temperature",
        "watch_attribute_temperature",
    ] {
        let ops = std::collections::HashSet::from([conflicting]);
        let err = project_attr(&multi, "DeviceApi", &[], &ops)
            .expect_err("readwrite @server_stream attribute must reject collision");
        assert!(matches!(
            &err,
            crate::error::ParseError::Message(msg) if msg.contains(conflicting)
        ));
    }

    let mut bag = crate::diagnostic::DiagnosticBag::new();
    let diag_ops =
        std::collections::HashSet::from(["set_attribute_temperature", "watch_attribute_pressure"]);
    collect_attr_diagnostics(&multi, "api::DeviceApi", &diag_ops, &mut bag);
    assert_eq!(bag.as_slice().len(), 2);
    assert_eq!(
        bag.as_slice()[0].location.as_deref(),
        Some("api::DeviceApi::temperature")
    );
    assert_eq!(
        bag.as_slice()[1].location.as_deref(),
        Some("api::DeviceApi::pressure")
    );

    let readonly_raises = AttrDcl {
        annotations: Vec::new(),
        decl: AttrDclInner::ReadonlyAttrSpec(ReadonlyAttrSpec {
            ty: string_ty(),
            declarator: ReadonlyAttrDeclarator::WithRaises {
                declarator: SimpleDeclarator("status".to_string()),
                raises: crate::hir::RaisesExpr(Vec::new()),
            },
        }),
    };
    let (methods, watches) = project_attr(
        &readonly_raises,
        "DeviceApi",
        &[],
        &std::collections::HashSet::new(),
    )
    .expect("readonly raises");
    assert_eq!(methods.len(), 1);
    assert_eq!(methods[0].name, "get_attribute_status");
    assert_eq!(methods[0].rpc_name, "DeviceApi.get_attribute_status");
    assert!(watches.is_empty());
}
