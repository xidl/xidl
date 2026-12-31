use crate::error::IdlcResult;
use serde_json::{Value, json};

#[test]
fn scalar_constraints_reach_components_and_rest_parameters() -> IdlcResult<()> {
    let source = r#"
        module demo {
            const uint32 CAP = 100;
            enum Shade { @rename("green") GREEN, BLUE };
            typedef int32 Count;
            struct PageRequest {
                @range(min = 1, max = 1000) uint32 limit;
                @optional @min(-10) @default(-2) Count offset;
                @default(Shade::GREEN) Shade color;
                @default(false) boolean enabled;
                @default("compact") string mode;
                @range(min = 0.25, max = 1.5) @default(0.75) double factor;
                @max(18446744073709551614) @default(18446744073709551613) uint64 cursor;
            };
            interface Items {
                @get(path = "/items{?limit}")
                void list_items(@query @optional @range(min = 1, max = 1000) uint32 limit);

                @get(path = "/items/{id}")
                void inspect(@path @min(1) uint32 id,
                             @header @max(CAP * 2) @default(6) int16 size,
                             @cookie @default(true) boolean active);
            };
        };
    "#;
    let files = crate::generate_from_source("openapi", source, Default::default())?;
    let doc: Value = serde_json::from_str(files[0].content())?;
    assert_eq!(doc["openapi"], "3.1.0");
    let schemas = &doc["components"]["schemas"];
    let page = &schemas["demo.PageRequest"];
    let fields = &page["properties"];
    let limit = json!({"type":"integer", "format":"int64", "minimum":1, "maximum":1000});
    assert_eq!(fields["limit"], limit);
    assert_eq!(fields["cursor"]["format"], "uint64");
    assert_eq!(fields["cursor"]["maximum"], u64::MAX - 1);
    assert_eq!(fields["cursor"]["default"], u64::MAX - 2);
    assert_eq!(
        fields["offset"]["allOf"][0]["$ref"],
        "#/components/schemas/demo.Count"
    );
    assert_eq!(fields["offset"]["allOf"][1]["minimum"], -10);
    assert_eq!(fields["offset"]["default"], -2);
    assert_eq!(schemas["demo.Count"]["minimum"], i32::MIN);
    assert_eq!(fields["color"]["default"], "green");
    assert_eq!(fields["enabled"]["default"], false);
    assert_eq!(fields["mode"]["default"], "compact");
    assert_eq!(
        fields["factor"],
        json!({
            "type": "number", "format": "double", "minimum": 0.25, "maximum": 1.5, "default": 0.75
        })
    );
    assert!(
        page["required"]
            .as_array()
            .is_some_and(|names| !names.contains(&json!("offset")))
    );
    let query = &doc["paths"]["/items"]["get"]["parameters"][0];
    assert_eq!(query["schema"], limit);
    assert_eq!(query["required"], false);
    let params = &doc["paths"]["/items/{id}"]["get"]["parameters"];
    assert_eq!(params[0]["schema"]["minimum"], 1);
    assert_eq!(params[0]["schema"]["maximum"], u32::MAX);
    assert_eq!(params[1]["schema"]["minimum"], i16::MIN);
    assert_eq!(params[1]["schema"]["maximum"], 200);
    assert_eq!(params[1]["schema"]["default"], 6);
    assert_eq!(params[2]["schema"]["default"], true);
    Ok(())
}

#[test]
fn scalar_constraints_reach_exception_headers_and_body() -> IdlcResult<()> {
    let source = r#"
        @http(429)
        exception RateLimited {
            @header("Retry-After") @range(min = 1, max = 3600) uint32 retry_after;
            @min(100) uint32 code;
        };
        interface Items {
            @get(path = "/items")
            void list() raises (RateLimited);
        };
    "#;
    let files = crate::generate_from_source("openapi", source, Default::default())?;
    let doc: Value = serde_json::from_str(files[0].content())?;
    let header = &doc["paths"]["/items"]["get"]["responses"]["429"]["headers"]["Retry-After"];
    assert_eq!(header["schema"]["minimum"], 1);
    assert_eq!(header["schema"]["maximum"], 3600);
    assert_eq!(
        doc["paths"]["/items"]["get"]["responses"]["429"]["content"]["application/json"]["schema"]
            ["$ref"],
        "#/components/schemas/RateLimited"
    );
    let body_props = &doc["components"]["schemas"]["RateLimited"]["properties"];
    assert!(body_props.get("retry_after").is_none());
    assert_eq!(body_props["code"]["minimum"], 100);
    assert_eq!(body_props["code"]["maximum"], u32::MAX);
    Ok(())
}
