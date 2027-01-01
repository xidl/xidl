use std::collections::HashMap;

use crate::hir;

fn parse(source: &str) -> hir::Specification {
    let typed = crate::parser::parser_text(source).expect("parse idl");
    crate::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        std::path::Path::new("input.idl"),
    )
    .expect("project hir")
}

#[test]
fn projects_unary_method_request_and_result_shapes() {
    let spec = parse(
        r#"
        module math {
          interface Calc {
            long add(in long a, @optional in long b, out long sum);
          };
        };
        "#,
    );
    let doc = super::project(&spec).expect("jsonrpc hir");
    let method = &doc.interfaces[0].methods[0];
    assert_eq!(method.rpc_name, "math.Calc.add");
    let req: Vec<_> = method
        .request_fields
        .iter()
        .map(|f| (f.name.as_str(), f.wire_name.as_str(), f.required, f.source))
        .collect();
    assert_eq!(
        req,
        vec![
            ("a", "a", true, super::JsonRpcFieldSource::Param),
            ("b", "b", false, super::JsonRpcFieldSource::Param),
        ]
    );
    let resp: Vec<_> = method
        .response_fields
        .iter()
        .map(|f| (f.name.as_str(), f.source))
        .collect();
    assert_eq!(
        resp,
        vec![
            ("return", super::JsonRpcFieldSource::Return),
            ("sum", super::JsonRpcFieldSource::Param),
        ]
    );
    assert_eq!(
        method.response_kind,
        super::JsonRpcResponseKind::MultiOutput
    );
}

#[test]
fn projects_attribute_implied_methods_and_watch_helpers() {
    let spec = parse(
        r#"
        interface Device {
          @server_stream readonly attribute string status;
        };
        "#,
    );
    let doc = super::project(&spec).expect("jsonrpc hir");
    let interface = &doc.interfaces[0];
    assert_eq!(interface.methods.len(), 2);
    assert_eq!(
        interface.methods[0].source,
        super::JsonRpcMethodSource::AttributeGet
    );
    assert_eq!(
        interface.methods[1].kind,
        super::JsonRpcMethodKind::StreamSource
    );
    assert_eq!(
        interface.watch_methods[0].getter_name,
        "get_attribute_status"
    );
    assert_eq!(
        interface.watch_methods[0].watch_name,
        "watch_attribute_status"
    );
    assert_eq!(
        interface.watch_methods[0].stream_rpc_name,
        "Device.watch_attribute_status"
    );
}

#[test]
fn projects_stream_method_kinds() {
    let spec = parse(
        r#"
        interface Feed {
          @server_stream string watch();
          @server_stream void watch_out(out string item);
          @server_stream string watch_multi(out long seq);
          @server_stream void watch_raw();
          @client_stream void upload(in string value);
          @bidi_stream void chat(in string input, out string output);
        };
        "#,
    );
    let doc = super::project(&spec).expect("jsonrpc hir");
    let methods = &doc.interfaces[0].methods;
    assert_eq!(methods[0].kind, super::JsonRpcMethodKind::ServerStream);
    assert_eq!(
        methods[0].response_kind,
        super::JsonRpcResponseKind::SingleReturn
    );
    assert!(matches!(
        methods[0].stream_item,
        Some(hir::TypeSpec::StringType(hir::StringType { bound: None }))
    ));
    assert_eq!(methods[1].kind, super::JsonRpcMethodKind::ServerStream);
    assert!(methods[1].stream_item.is_none());
    assert_eq!(
        methods[1].response_kind,
        super::JsonRpcResponseKind::SingleOutput
    );
    assert_eq!(methods[2].kind, super::JsonRpcMethodKind::ServerStream);
    assert!(methods[2].stream_item.is_none());
    assert_eq!(
        methods[2].response_kind,
        super::JsonRpcResponseKind::MultiOutput
    );
    assert_eq!(methods[3].kind, super::JsonRpcMethodKind::ServerStream);
    assert!(methods[3].stream_item.is_none());
    assert_eq!(methods[3].response_kind, super::JsonRpcResponseKind::Empty);
    assert_eq!(methods[4].kind, super::JsonRpcMethodKind::ClientStream);
    assert!(methods[4].stream_item.is_none());
    assert_eq!(methods[4].request_fields[0].name, "value");
    assert_eq!(methods[4].response_kind, super::JsonRpcResponseKind::Empty);
    assert_eq!(methods[5].kind, super::JsonRpcMethodKind::BidiStream);
    assert!(methods[5].stream_item.is_none());
    assert_eq!(methods[5].request_fields[0].name, "input");
    assert_eq!(methods[5].response_fields[0].name, "output");
}
