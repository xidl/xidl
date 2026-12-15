use super::*;
use crate::error::ParseError;

#[test]
fn from_props_and_find_interface_cover_success_and_failure_paths() {
    let err = RestHirDocument::from_props(&hir::ParserProperties::new()).expect_err("missing prop");
    assert!(
        matches!(err, ParseError::Message(message) if message.contains("missing rest_hir properties"))
    );

    let doc = RestHirDocument {
        spec: hir::Specification(Vec::new()),
        document: HttpDocumentMetadata::default(),
        interfaces: vec![HttpInterface {
            doc: None,
            name: "CityApi".to_string(),
            module_path: vec!["api".to_string()],
            operations: Vec::new(),
        }],
    };
    let mut props = hir::ParserProperties::new();
    props.insert("rest_hir".to_string(), serde_json::to_value(&doc).unwrap());

    let parsed = RestHirDocument::from_props(&props).expect("rest_hir");
    assert!(
        parsed
            .find_interface(&["api".to_string()], "CityApi")
            .is_some()
    );
    assert!(
        parsed
            .find_interface(&["other".to_string()], "CityApi")
            .is_none()
    );
}

#[test]
fn projected_version_metadata_preserves_nested_contract_versions() {
    let mut metadata = HttpDocumentMetadata {
        version_values: [("v1".into(), "2026-01-01".into())].into_iter().collect(),
        ..Default::default()
    };
    assert_eq!(
        metadata.api_version(&["v1".into(), "billing".into()]),
        Some("2026-01-01")
    );
    assert_eq!(metadata.api_version(&[]), None);
    assert_eq!(metadata.api_version(&["missing".into()]), None);
    metadata.version = Some("2026-04-01".into());
    assert_eq!(metadata.api_version(&[]), Some("2026-04-01"));
    assert_eq!(
        metadata.api_version(&["v1".into(), "billing".into()]),
        Some("2026-04-01")
    );
}

#[test]
fn documentation_survives_version_projection_and_rest_serialization() {
    use crate::pipeline::{Pipeline, ProjectedHir};

    let source = r#"
        @version enum Api { v1, v2 };
        /// No such widget.
        @http(404) exception Missing { string reason; };
        /// Widget operations.
        interface Widgets {
            /// Find a widget.
            ///
            /// Preserve \n and "quotes".
            @get(path="/widgets/{id}")
            string find(
                /// Identifier.
                @path string id,
                /// Page size.
                @query uint32 limit,
                /// Request key.
                @header string key,
                /// Region.
                @cookie string region
            ) raises (Missing);
            /// Health.
            readonly attribute boolean online;
            /// List widgets.
            @get(path="/widgets") string list_widgets();
        };
    "#;
    for documented in [true, false] {
        let idl = source
            .lines()
            .filter(|line| documented || !line.trim_start().starts_with("///"))
            .collect::<Vec<_>>()
            .join("\n");
        let ProjectedHir::Http(document) = Pipeline::project_typed_ast(
            crate::parser::parser_text(&idl).unwrap(),
            [("hir_kind".into(), "http".into())].into(),
            "docs.idl",
        )
        .unwrap() else {
            panic!("expected HTTP projection")
        };
        let json = serde_json::to_string(&document).unwrap();
        if !documented {
            assert!(!json.contains("\"doc\":"));
        }
        let decoded: RestHirDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.interfaces.len(), 2);
        assert_eq!(decoded.document.exceptions.len(), 2);
        for exception in &decoded.document.exceptions {
            assert_eq!(
                exception.doc.as_deref(),
                documented.then_some("No such widget.")
            );
        }
        for interface in &decoded.interfaces {
            assert_eq!(
                interface.doc.as_deref(),
                documented.then_some("Widget operations.")
            );
            let ops = &interface.operations;
            assert_eq!(
                ops[0].meta.doc.as_deref(),
                documented.then_some("Find a widget.\n\nPreserve \\n and \"quotes\".")
            );
            let params = &ops[0].signature.params;
            assert_eq!(params.len(), 4);
            for (param, doc) in
                params
                    .iter()
                    .zip(["Identifier.", "Page size.", "Request key.", "Region."])
            {
                assert_eq!(param.doc.as_deref(), documented.then_some(doc));
            }
            assert_eq!(ops[1].meta.doc.as_deref(), documented.then_some("Health."));
            assert_eq!(
                ops[2].meta.doc.as_deref(),
                documented.then_some("List widgets.")
            );
        }
    }
}
