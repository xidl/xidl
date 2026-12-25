use super::schema::schema_for_struct;
use super::*;
use xidl_parser::hir;

fn doc_annotation(text: &str) -> hir::Annotation {
    hir::Annotation::Builtin {
        name: "doc".to_string(),
        params: Some(hir::AnnotationParams::Raw(format!("\"{}\"", text))),
    }
}

#[test]
fn schema_for_struct_applies_doc_to_fields() {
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
    let schema = schema_for_struct(&[member]);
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
        "versioned": { "$ref": "#/components/schemas/billing.v2.Invoice" }
    });
    units.rewrite(&mut payload, &std::collections::BTreeMap::new());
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
}

#[test]
fn bounded_sequence_sets_max_items_only_and_u32_uses_int64_format() {
    let bounded_seq = hir::TypeSpec::SequenceType(hir::SequenceType {
        ty: Box::new(hir::TypeSpec::IntegerType(hir::IntegerType::U32)),
        len: Some(hir::PositiveIntConst(hir::ConstExpr::Literal(
            hir::Literal::IntegerLiteral(hir::IntegerLiteral("4".to_string())),
        ))),
    });
    let schema = super::schema_types::schema_for_type(&bounded_seq);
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
