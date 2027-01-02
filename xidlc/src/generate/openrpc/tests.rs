use super::context::OpenRpcContext;
use super::*;
use xidl_parser::hir;

fn doc_annotation(text: &str) -> hir::Annotation {
    hir::Annotation::Builtin {
        name: "doc".to_string(),
        params: Some(hir::AnnotationParams::Raw(format!("\"{}\"", text))),
    }
}

fn render_from_idl(source: &str) -> Value {
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        std::collections::HashMap::new(),
        std::path::Path::new("scoped.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("project jsonrpc hir");
    render_openrpc(&doc, &DocumentUnits::default())
}

fn collect_local_refs(value: &Value, refs: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get("$ref")
                && let Some(name) = reference.strip_prefix("#/components/schemas/")
            {
                refs.push(name.to_string());
            }
            for nested in map.values() {
                collect_local_refs(nested, refs);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_local_refs(item, refs);
            }
        }
        _ => {}
    }
}

fn assert_all_local_refs_resolve(rendered: &Value) {
    let mut refs = Vec::new();
    collect_local_refs(rendered, &mut refs);
    if refs.is_empty() {
        return;
    }
    let schemas = rendered["components"]["schemas"]
        .as_object()
        .expect("components.schemas must exist when local $refs exist");
    for target in &refs {
        assert!(
            schemas.contains_key(target),
            "dangling $ref '#/components/schemas/{target}'; available schemas: {:?}",
            schemas.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn openrpc_schema_for_struct_applies_doc_to_fields() {
    let member = hir::Member {
        constraints: None,
        annotations: vec![doc_annotation("field doc")],
        ty: hir::TypeSpec::IntegerType(hir::IntegerType::I32),
        ident: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "value".to_string(),
        ))],
        default: None,
        field_id: None,
        recursive: false,
    };
    let schema = OpenRpcContext::default().schema_for_members(&[], &[member], &[]);
    let Value::Object(map) = schema else {
        panic!("expected object schema");
    };
    let Value::Object(props) = map.get("properties").expect("properties") else {
        panic!("expected properties");
    };
    let Value::Object(value_schema) = props.get("value").expect("value") else {
        panic!("expected value schema");
    };
    assert_eq!(
        value_schema.get("description").and_then(Value::as_str),
        Some("field doc")
    );
}

#[test]
fn openrpc_reads_document_meta_and_rewrites_versioned_vs_unversioned_unit_refs() {
    let doc = JsonRpcHirDocument {
        spec: hir::Specification(vec![]),
        document: xidl_parser::jsonrpc_hir::JsonRpcDocumentMeta {
            package: Some("billing-rpc".to_string()),
            version: Some("2.4.0".to_string()),
        },
        interfaces: vec![],
    };
    let props = serde_json::from_value(serde_json::json!({
        "xidl_imports": [
            { "prefix": "models", "versions": [] },
            { "prefix": "billing", "versions": ["v1", "v2"] }
        ]
    }))
    .expect("import properties");
    let units = DocumentUnits::of(&props).expect("decode document units");
    let rendered = render_openrpc(&doc, &units);
    assert_eq!(rendered["info"]["title"], "billing-rpc");
    assert_eq!(rendered["info"]["version"], "2.4.0");

    let mut payload = serde_json::json!({
        "unversioned_module": { "$ref": "#/components/schemas/models.common.Invoice" },
        "unversioned_top": { "$ref": "#/components/schemas/models.Invoice" },
        "versioned": { "$ref": "#/components/schemas/billing.v2.Invoice" },
        "local_shadow": { "$ref": "#/components/schemas/models.LocalOnly" },
        "unknown_prefix": { "$ref": "#/components/schemas/other.Type" }
    });
    let local_schemas = std::collections::BTreeMap::from([(
        "models.LocalOnly".to_string(),
        serde_json::json!({ "type": "object" }),
    )]);
    units.rewrite(&mut payload, &local_schemas);
    assert_eq!(
        payload["unversioned_module"]["$ref"],
        "openrpc_models.json#/components/schemas/common.Invoice"
    );
    assert_eq!(
        payload["unversioned_top"]["$ref"],
        "openrpc_models.json#/components/schemas/Invoice"
    );
    assert_eq!(
        payload["versioned"]["$ref"],
        "openrpc_billing.v2.json#/components/schemas/v2.Invoice"
    );
    assert_eq!(
        payload["local_shadow"]["$ref"], "#/components/schemas/models.LocalOnly",
        "local schema matching an imported prefix must stay local"
    );
    assert_eq!(
        payload["unknown_prefix"]["$ref"], "#/components/schemas/other.Type",
        "unknown prefix must not be rewritten"
    );
}

#[test]
fn openrpc_bounded_sequence_sets_max_items_only_and_u32_uses_int64_format() {
    let bounded_seq = hir::TypeSpec::SequenceType(hir::SequenceType {
        ty: Box::new(hir::TypeSpec::IntegerType(hir::IntegerType::U32)),
        len: Some(hir::PositiveIntConst(hir::ConstExpr::Literal(
            hir::Literal::IntegerLiteral(hir::IntegerLiteral("4".to_string())),
        ))),
    });
    let schema = OpenRpcContext::default().schema_for_type(&[], &bounded_seq);
    assert_eq!(schema["type"], "array");
    assert_eq!(schema["maxItems"], 4);
    assert!(
        schema.get("minItems").is_none(),
        "bounded sequence must not set minItems: {schema}"
    );
    assert_eq!(schema["items"]["type"], "integer");
    assert_eq!(schema["items"]["format"], "int64");
    assert_eq!(schema["items"]["minimum"], 0);
}

#[test]
fn openrpc_resolves_module_scoped_refs_emits_by_name_and_preserves_ref_descriptions() {
    let rendered = render_from_idl(
        r#"
        module common {
            struct Meta {
                string id;
            };
        };

        module app {
            struct Envelope {
                /// Forward referenced payload
                Payload body;
                /// Cross-module metadata
                common::Meta meta;
            };

            struct Payload {
                string text;
            };

            union Event switch(long) {
                case 1: Envelope envelope;
                default: Payload fallback;
            };

            module nested {
                struct Filter {
                    Envelope sample;
                    common::Meta meta;
                };

                interface StreamService {
                    Envelope fetch(in Filter filter);
                    @server_stream
                    Event watch_direct(in Filter filter);
                    @server_stream
                    void watch_wrapped(in Filter filter, out Envelope envelope);
                    @server_stream
                    void watch_raw();
                };
            };
        };
    "#,
    );

    assert_all_local_refs_resolve(&rendered);
    let schemas = rendered["components"]["schemas"]
        .as_object()
        .expect("components.schemas");

    let envelope_props = &schemas["app.Envelope"]["properties"];
    assert_eq!(
        envelope_props["body"]["$ref"],
        "#/components/schemas/app.Payload"
    );
    assert_eq!(
        envelope_props["body"]["description"],
        "Forward referenced payload"
    );
    assert_eq!(
        envelope_props["meta"]["$ref"],
        "#/components/schemas/common.Meta"
    );
    assert_eq!(
        envelope_props["meta"]["description"],
        "Cross-module metadata"
    );

    let event_variants = schemas["app.Event"]["oneOf"].as_array().expect("oneOf");
    assert_eq!(
        event_variants[0],
        json!({
            "type": "object",
            "properties": {
                "tag": { "type": "string", "enum": ["1"] },
                "envelope": { "$ref": "#/components/schemas/app.Envelope" },
                "data": { "$ref": "#/components/schemas/app.Envelope" }
            },
            "required": ["tag", "data"]
        })
    );
    assert_eq!(
        event_variants[1],
        json!({
            "type": "object",
            "properties": {
                "tag": { "type": "string", "enum": ["default"] },
                "fallback": { "$ref": "#/components/schemas/app.Payload" },
                "data": { "$ref": "#/components/schemas/app.Payload" }
            },
            "required": ["tag", "data"]
        })
    );

    let methods = rendered["methods"].as_array().expect("methods");
    assert_eq!(methods.len(), 4);
    for method in methods {
        assert_eq!(method["paramStructure"], "by-name");
    }
    let by_name = |name: &str| {
        methods
            .iter()
            .find(|m| m["name"] == name)
            .expect("method present")
    };
    let fetch = by_name("app.nested.StreamService.fetch");
    assert_eq!(
        fetch["params"][0]["schema"],
        json!({ "$ref": "#/components/schemas/app.nested.Filter" })
    );
    assert_eq!(
        fetch["result"]["schema"],
        json!({
            "type": "object",
            "properties": {
                "return": { "$ref": "#/components/schemas/app.Envelope" }
            },
            "required": ["return"]
        })
    );
    assert!(fetch.get("x-xidl-stream").is_none());

    let expected_stream_ext = json!({
        "mode": "server",
        "codec": "json",
        "delivery": "direct"
    });
    let watch_direct = by_name("app.nested.StreamService.watch_direct");
    assert_eq!(
        watch_direct["result"]["schema"],
        json!({ "$ref": "#/components/schemas/app.Event" })
    );
    assert_eq!(watch_direct["x-xidl-stream"], expected_stream_ext);

    let watch_wrapped = by_name("app.nested.StreamService.watch_wrapped");
    assert_eq!(
        watch_wrapped["result"]["schema"],
        json!({
            "type": "object",
            "properties": {
                "envelope": { "$ref": "#/components/schemas/app.Envelope" }
            },
            "required": ["envelope"]
        })
    );
    assert_eq!(watch_wrapped["x-xidl-stream"], expected_stream_ext);

    let watch_raw = by_name("app.nested.StreamService.watch_raw");
    assert_eq!(watch_raw["result"]["schema"], json!({}));
    assert_eq!(watch_raw["x-xidl-stream"], expected_stream_ext);
}
