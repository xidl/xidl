#![cfg(all(
    feature = "gen-openapi",
    feature = "gen-typescript-rest",
    feature = "gen-go-rest",
    feature = "gen-rust-axum"
))]

use serde_json::{Value, json};
use std::{collections::HashMap, path::Path};
use xidlc::driver::Generator;

const WIDGETS: &str = r#"
module demo {
    /// Widget resource.
    struct Widget {
        /// Unique widget identifier.
        string id;
    };

    /// Widget management operations.
    interface Widgets {
        /// Create a widget.
        @post(path = "/widgets")
        Widget create_widget(
            /// Idempotency token used to deduplicate retries.
            @header @rename("Idempotency-Key") string idempotency_key,
            /// Maximum number of items to return.
            @query @optional uint32 limit
        );
    };
};
"#;

const LOOKUP: &str = r#"
    /// Unknown widget.
    ///
    /// Check the identifier.
    @http(404) exception Missing { string message; };
    @http(403) exception Denied { string message; };
    struct Widget { string id; };
    /// Widget operations.
    interface Widgets {
        /// Find the
        /// requested widget.
        ///
        /// Literal */ stays text.
        @deprecated(since="2025-02-01")
        @get(path="/widgets/{id}")
        Widget lookup(
            /// Widget identifier.
            @path string id,
            /// Page size.
            @deprecated(after="2027-01-01") @query @optional uint32 limit,
            /// Correlation key.
            @header @rename("X-Trace") string trace,
            /// Saved locale.
            @cookie string locale
        ) raises (Missing, Denied);
        ///
        /// Create a widget.
        @post(path="/widgets")
        Widget create(
            /// The new widget.
            in Widget widget,
            /// How many.
            @deprecated in uint32 quantity
        );
    };
"#;

fn generate(target: &str, source: &str) -> String {
    Generator::new(target.into())
        .generate_from_idl(
            source,
            Path::new("docs.idl"),
            HashMap::from([
                ("enable_client".into(), true.into()),
                ("enable_server".into(), true.into()),
                ("openapi_version".into(), "3.1".into()),
            ]),
        )
        .unwrap()
        .iter()
        .map(|file| file.content())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn openapi_preserves_the_widget_contract_and_wire_parameter_names() {
    let document: Value = serde_json::from_str(&generate("openapi", WIDGETS)).unwrap();
    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(
        document["tags"],
        json!([{"name":"Widgets", "description":"Widget management operations."}])
    );
    let create = &document["paths"]["/widgets"]["post"];
    assert_eq!(create["summary"], "Create a widget.");
    assert_eq!(create["description"], create["summary"]);
    for (name, doc) in [
        ("limit", "Maximum number of items to return."),
        (
            "Idempotency-Key",
            "Idempotency token used to deduplicate retries.",
        ),
    ] {
        assert!(
            create["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["name"] == name && p["description"] == doc)
        );
    }
}

#[test]
fn openapi_merges_paragraphs_and_deprecation_without_losing_error_docs() {
    let document: Value = serde_json::from_str(&generate("openapi", LOOKUP)).unwrap();
    let lookup = &document["paths"]["/widgets/{id}"]["get"];
    assert_eq!(
        document["paths"]["/widgets"]["post"]["summary"],
        "Create a widget."
    );
    let fields = &document["paths"]["/widgets"]["post"]["requestBody"]["content"]["application/json"]
        ["schema"]["properties"];
    assert_eq!(
        fields["widget"]["allOf"][0]["$ref"],
        "#/components/schemas/Widget"
    );
    assert_eq!(lookup["responses"]["403"]["description"], "Error: Denied");
    let params = lookup["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|param| json!([param["in"], param["name"], param["description"]]))
        .collect::<Vec<_>>();
    insta::assert_json_snapshot!(json!({
        "summary": lookup["summary"],
        "description": lookup["description"],
        "parameters": params,
        "body": [fields["widget"]["description"], fields["quantity"]["description"]],
        "exception": document["components"]["schemas"]["Missing"]["description"],
        "response": lookup["responses"]["404"]["description"],
    }));
}

#[test]
fn clients_services_and_model_fields_emit_native_comments() {
    for (target, marker, field) in [
        ("typescript-rest", " * ", "@param id - Widget identifier."),
        ("rust-axum", "/// ", "- `id`: Widget identifier."),
        ("go-rest", "// ", "Widget identifier."),
    ] {
        let output = generate(target, LOOKUP);
        for doc in ["Widget operations.", "Find the"] {
            assert!(
                output.matches(&format!("{marker}{doc}")).count() >= 2,
                "{target}: {doc}"
            );
        }
        for doc in [field, "Unknown widget."] {
            assert!(
                output.contains(&format!("{marker}{doc}")),
                "{target}: {doc}"
            );
        }
        if target == "typescript-rest" {
            assert!(output.contains(r" * Literal *\/ stays text."));
            assert!(output.contains(" * @deprecated After 2027-01-01"));
        }
    }
}

#[test]
fn undocumented_body_parameters_keep_their_original_wire_schemas() {
    let source = r#"
        struct Widget { string id; };
        interface Widgets {
            @post(path="/widgets") Widget update(@deprecated in Widget widget);
        };
    "#;
    let document: Value = serde_json::from_str(&generate("openapi", source)).unwrap();
    assert_eq!(
        document["paths"]["/widgets"]["post"]["requestBody"]["content"]["application/json"]["schema"],
        json!({"$ref": "#/components/schemas/Widget"})
    );
}
