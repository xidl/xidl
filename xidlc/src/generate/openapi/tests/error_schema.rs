use super::super::OpenApiProjection;
use crate::error::IdlcResult;
use serde_json::{Value, json};
use xidl_parser::hir::ParserProperties;
use xidl_parser::pipeline::Pipeline;

impl OpenApiProjection {
    fn render_source(source: &str, props: &ParserProperties) -> IdlcResult<Value> {
        let typed = xidl_parser::parser::parser_text(source)?;
        let spec = Pipeline::lower_spec_default(typed)?;
        let document = xidl_parser::rest_hir::project(&spec)?;
        Self::render(&document, props)
    }
}

#[test]
fn declared_errors_replace_all_default_responses() -> IdlcResult<()> {
    let doc = OpenApiProjection::render_source(
        r#"
        module demo {
            @http(400) exception BadRequest { string message; };
            @http(401) exception Unauthorized { string message; };
            @http(500) exception InternalError { string message; };
            interface Items {
                @get(path = "/items/{id}")
                string get_item(@path string id) raises(BadRequest, InternalError);

                @http_basic
                @get(path = "/private/{id}")
                string secret(@path string id) raises(BadRequest, Unauthorized, InternalError);
            };
        };
        "#,
        &Default::default(),
    )?;
    for path in ["/items/{id}", "/private/{id}"] {
        let responses = &doc["paths"][path]["get"]["responses"];
        for (status, name) in [("400", "BadRequest"), ("500", "InternalError")] {
            assert_eq!(
                responses[status]["content"]["application/json"]["schema"]["$ref"],
                format!("#/components/schemas/demo.{name}")
            );
        }
    }
    let secured = &doc["paths"]["/private/{id}"]["get"]["responses"];
    assert_eq!(
        secured["401"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/demo.Unauthorized"
    );
    assert!(doc["components"]["schemas"].get("Error").is_none());
    Ok(())
}

#[test]
fn implicit_errors_share_the_default_schema() -> IdlcResult<()> {
    let doc = OpenApiProjection::render_source(
        r#"
        interface Items {
            @http_basic
            @get(path = "/items/{id}")
            string get_item(@path string id);
        };
        "#,
        &Default::default(),
    )?;
    let responses = &doc["paths"]["/items/{id}"]["get"]["responses"];
    for status in ["400", "401", "500"] {
        assert_eq!(
            responses[status]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/Error"
        );
    }
    assert_eq!(
        doc["components"]["schemas"]["Error"],
        json!({
            "type": "object",
            "required": ["code", "msg"],
            "properties": {
                "code": { "type": "integer" },
                "msg": { "type": "string" },
                "details": { "type": "object" }
            }
        })
    );
    Ok(())
}

#[test]
fn a_webhook_can_be_the_only_default_error_consumer() -> IdlcResult<()> {
    let doc = OpenApiProjection::render_source(
        r#"
        @http(500) exception InternalError { string message; };
        @webhooks interface Receiver {
            @http_basic
            void receive() raises(InternalError);
        };
        interface Health {
            string ping() raises(InternalError);
        };
        "#,
        &Default::default(),
    )?;
    let responses = &doc["webhooks"]["Receiver.receive"]["post"]["responses"];
    assert_eq!(
        responses["401"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/Error"
    );
    assert!(doc["components"]["schemas"]["Error"].is_object());
    Ok(())
}

#[test]
fn discarded_route_does_not_register_an_unused_error() -> IdlcResult<()> {
    let doc = OpenApiProjection::render_source(
        r#"
        @http(500) exception InternalError { string message; };
        interface First {
            @get(path = "/one") string typed() raises(InternalError);
        };
        interface Second {
            @get(path = "/one") string untyped();
        };
        "#,
        &Default::default(),
    )?;
    assert_eq!(doc["paths"]["/one"]["get"]["operationId"], "First.typed");
    assert!(doc["components"]["schemas"].get("Error").is_none());
    Ok(())
}

#[test]
fn default_error_is_local_to_each_compilation_unit() -> IdlcResult<()> {
    use crate::driver::{ArgsGenerate, Driver};
    use std::fs;

    let root = tempfile::tempdir()?;
    let api = root.path().join("api.idl");
    let output = root.path().join("out");
    let source = r#"
        import "models.idl";
        @http(500) exception InternalError { string message; };
        interface Items {
            @get(path = "/item")
            models::Item get_item() raises(InternalError);
        };
    "#;
    fs::write(&api, source)?;
    fs::write(
        root.path().join("models.idl"),
        "struct Item { string id; }; interface Health { string ping(); };",
    )?;
    Driver::run(ArgsGenerate {
        lang: "openapi".into(),
        out_dir: output.to_string_lossy().into_owned(),
        files: vec![api],
        client: false,
        server: false,
        dry_run: false,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
    })?;
    let api: Value = serde_json::from_slice(&fs::read(output.join("openapi_api.json"))?)?;
    let models: Value = serde_json::from_slice(&fs::read(output.join("openapi_models.json"))?)?;
    let success = &api["paths"]["/item"]["get"]["responses"]["200"];
    assert_eq!(
        success["content"]["application/json"]["schema"]["$ref"],
        "openapi_models.json#/components/schemas/Item"
    );
    assert!(api["components"]["schemas"].get("Error").is_none());
    assert!(models["components"]["schemas"]["Error"].is_object());

    // HTTP documentation projects the same unit from its HIR and import metadata.
    let props = ParserProperties::from([(
        crate::units::IMPORT_PROPERTY.to_string(),
        json!([{ "prefix": "models", "versions": [] }]),
    )]);
    assert_eq!(OpenApiProjection::render_source(source, &props)?, api);
    Ok(())
}

#[test]
fn empty_interface_has_no_synthetic_components() -> IdlcResult<()> {
    let doc = OpenApiProjection::render_source("interface Empty {};", &Default::default())?;
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["components"], json!({}));
    Ok(())
}
