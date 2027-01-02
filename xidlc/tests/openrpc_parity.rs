use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

fn generate_openrpc_json(source: &str) -> Value {
    let mut generator = xidlc::driver::Generator::new("openrpc".to_string());
    let files = generator
        .generate_from_idl(source, Path::new("service.idl"), HashMap::new())
        .expect("generate openrpc");
    assert_eq!(files.len(), 1, "expected single openrpc_service.json");
    assert_eq!(files[0].path(), "openrpc_service.json");
    serde_json::from_str(files[0].content()).expect("valid openrpc json")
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

fn assert_ref_integrity(doc: &Value) {
    let mut refs = Vec::new();
    collect_local_refs(doc, &mut refs);
    if refs.is_empty() {
        return;
    }
    let schemas = doc["components"]["schemas"]
        .as_object()
        .expect("components.schemas present");
    for name in &refs {
        let target = schemas.get(name).unwrap_or_else(|| {
            panic!(
                "dangling $ref '#/components/schemas/{name}'; schemas: {:?}",
                schemas.keys().collect::<Vec<_>>()
            )
        });
        assert_ne!(
            target.get("$ref").and_then(Value::as_str),
            Some(format!("#/components/schemas/{name}").as_str()),
            "self-referential $ref cycle on schema '{name}'"
        );
    }
}

fn find_method<'a>(doc: &'a Value, name: &str) -> &'a Value {
    doc["methods"]
        .as_array()
        .expect("methods array")
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("missing method {name}"))
}

#[test]
fn openrpc_oneway_errors_and_stream_result_contracts_align_with_jsonrpc_wire() {
    let doc = generate_openrpc_json(
        r#"
        module billing {
            exception NotFound {
                string account_id;
                @skip string internal_trace;
            };

            exception QuotaExceeded {
                @rename("limitCents") long limit_cents;
            };

            interface Service {
                @oneway
                void notify_login(in string user_id);

                long charge(in string account_id, inout long cents, out string receipt)
                    raises(NotFound, QuotaExceeded, NotFound);

                @server_stream
                readonly attribute string status raises(NotFound);

                attribute long limit getraises(NotFound) setraises(QuotaExceeded);

                @client_stream
                void upload_empty(in string chunk);

                @client_stream
                long upload_total(in long item);

                @client_stream
                void upload_out(in string item, out long count);

                @bidi_stream
                void pipe_empty(in string frame);

                @bidi_stream
                string pipe_return(in string frame);

                @bidi_stream
                void pipe_multi(in string frame, out string sender, out string text);
            };
        };
    "#,
    );

    assert_eq!(doc["openrpc"], "1.3.2");
    assert_ref_integrity(&doc);

    // @oneway notifications omit `result` and `errors` per OpenRPC 1.3.2 and emit `x-xidl-oneway`.
    let oneway = find_method(&doc, "billing.Service.notify_login");
    assert_eq!(oneway["paramStructure"], "by-name");
    assert!(
        oneway.get("result").is_none(),
        "oneway notification must omit result: {oneway}"
    );
    assert!(oneway.get("errors").is_none());
    assert_eq!(oneway["x-xidl-oneway"], json!(true));

    // Duplicate raises(...) entries are deduplicated and mapped to -32000 ErrorObjects.
    let charge = find_method(&doc, "billing.Service.charge");
    assert_eq!(
        charge["errors"],
        json!([
            {
                "code": -32000,
                "message": "NotFound",
                "data": { "$ref": "#/components/schemas/billing.NotFound" }
            },
            {
                "code": -32000,
                "message": "QuotaExceeded",
                "data": { "$ref": "#/components/schemas/billing.QuotaExceeded" }
            }
        ])
    );
    assert_eq!(
        charge["result"]["schema"],
        json!({
            "type": "object",
            "properties": {
                "return": { "type": "integer", "format": "int32" },
                "cents": { "type": "integer", "format": "int32" },
                "receipt": { "type": "string" }
            },
            "required": ["return", "cents", "receipt"]
        })
    );

    // Attribute getraises/setraises propagate to getter, setter, and @server_stream watch.
    let get_status = find_method(&doc, "billing.Service.get_attribute_status");
    let watch_status = find_method(&doc, "billing.Service.watch_attribute_status");
    assert_eq!(get_status["errors"][0]["message"], "NotFound");
    assert_eq!(watch_status["errors"][0]["message"], "NotFound");
    assert_eq!(
        watch_status["result"]["schema"],
        json!({ "type": "string" })
    );
    assert_eq!(watch_status["x-xidl-stream"]["mode"], "server");

    let get_limit = find_method(&doc, "billing.Service.get_attribute_limit");
    let set_limit = find_method(&doc, "billing.Service.set_attribute_limit");
    assert_eq!(get_limit["errors"][0]["message"], "NotFound");
    assert_eq!(set_limit["errors"][0]["message"], "QuotaExceeded");

    // @client_stream result contracts: Empty -> null, SingleReturn / SingleOutput -> wrapped object.
    assert_eq!(
        find_method(&doc, "billing.Service.upload_empty")["result"]["schema"],
        json!({ "type": "null" })
    );
    assert_eq!(
        find_method(&doc, "billing.Service.upload_total")["result"]["schema"],
        json!({
            "type": "object",
            "properties": { "return": { "type": "integer", "format": "int32" } },
            "required": ["return"]
        })
    );
    assert_eq!(
        find_method(&doc, "billing.Service.upload_out")["result"]["schema"],
        json!({
            "type": "object",
            "properties": { "count": { "type": "integer", "format": "int32" } },
            "required": ["count"]
        })
    );

    // @bidi_stream result contracts: Empty -> {}, SingleReturn / MultiOutput -> wrapped object.
    assert_eq!(
        find_method(&doc, "billing.Service.pipe_empty")["result"]["schema"],
        json!({})
    );
    assert_eq!(
        find_method(&doc, "billing.Service.pipe_return")["result"]["schema"],
        json!({
            "type": "object",
            "properties": { "return": { "type": "string" } },
            "required": ["return"]
        })
    );
    assert_eq!(
        find_method(&doc, "billing.Service.pipe_multi")["result"]["schema"],
        json!({
            "type": "object",
            "properties": {
                "sender": { "type": "string" },
                "text": { "type": "string" }
            },
            "required": ["sender", "text"]
        })
    );

    // Exception schemas honor @skip and @rename.
    let schemas = &doc["components"]["schemas"];
    assert!(
        schemas["billing.NotFound"]["properties"]
            .get("internal_trace")
            .is_none()
    );
    assert_eq!(
        schemas["billing.QuotaExceeded"]["properties"]["limitCents"],
        json!({ "type": "integer", "format": "int32" })
    );
}

#[test]
fn openrpc_unions_renames_inheritance_typedefs_arrays_and_forward_refs_remain_sound() {
    let doc = generate_openrpc_json(
        r#"
        module core {
            struct SharedId {
                string uuid;
            };

            struct BaseRecord {
                SharedId id;
            };
        };

        module domain {
            struct OpaqueForward;
            native RawHandle;

            @rename_all("camelCase")
            struct ChildRecord : core::BaseRecord {
                string first_name;
                @skip string secret_token;
                long matrix[2][3];
                OpaqueForward forward_ref;
                RawHandle handle;
            };

            @rename_all("snake_case")
            enum RoleKind {
                SUPER_ADMIN,
                @rename("guest_viewer")
                GUEST
            };

            typedef struct SelfNamed {
                string label;
            } SelfNamed;

            struct Upgraded {
                string plan;
            };

            @discriminator("kind")
            union DiscEvent switch(long) {
                case 1:
                case 2:
                    Upgraded upgraded;
            };

            @http
            union HttpEvent switch(::ContentType) {
                case ::ContentType::Json: Upgraded upgraded;
            };

            union InlineUnion switch(long) {
                case 1: struct InlinePayload { string detail; } inline_val;
            };

            interface Directory {
                ChildRecord inspect(
                    in SelfNamed target,
                    in RoleKind role,
                    in DiscEvent disc,
                    in HttpEvent http_ev,
                    in InlineUnion inline_ev
                );
            };
        };
    "#,
    );

    assert_ref_integrity(&doc);
    let schemas = &doc["components"]["schemas"];

    // Cross-module struct inheritance resolves parent fields in `core` scope (not `domain`).
    let child_props = &schemas["domain.ChildRecord"]["properties"];
    assert_eq!(
        child_props["id"]["$ref"],
        "#/components/schemas/core.SharedId"
    );
    assert!(child_props.get("firstName").is_some());
    assert!(child_props.get("secretToken").is_none());
    assert!(child_props.get("secret_token").is_none());

    // Multi-dimensional fixed array `long matrix[2][3]` wraps outer dimension 2 around inner 3.
    let matrix = &child_props["matrix"];
    assert_eq!(matrix["minItems"], 2);
    assert_eq!(matrix["maxItems"], 2);
    assert_eq!(matrix["items"]["minItems"], 3);
    assert_eq!(matrix["items"]["maxItems"], 3);
    assert_eq!(matrix["items"]["items"]["type"], "integer");

    // `typedef struct SelfNamed { ... } SelfNamed;` keeps its object schema without a $ref cycle.
    assert_eq!(schemas["domain.SelfNamed"]["type"], "object");
    assert_eq!(
        schemas["domain.SelfNamed"]["properties"]["label"]["type"],
        "string"
    );

    // Enum honors @rename_all and member @rename overrides.
    assert_eq!(
        schemas["domain.RoleKind"]["enum"],
        json!(["super_admin", "guest_viewer"])
    );

    // @discriminator("kind") union emits `allOf` with multi-label tag enum; @http emits field map.
    assert_eq!(
        schemas["domain.DiscEvent"]["oneOf"][0],
        json!({
            "allOf": [
                { "$ref": "#/components/schemas/domain.Upgraded" },
                {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["1", "2"] }
                    },
                    "required": ["kind"]
                }
            ]
        })
    );
    assert_eq!(
        schemas["domain.HttpEvent"]["oneOf"][0],
        json!({
            "type": "object",
            "properties": {
                "upgraded": { "$ref": "#/components/schemas/domain.Upgraded" }
            },
            "required": ["upgraded"]
        })
    );
    assert_eq!(
        schemas["domain.InlinePayload"]["properties"]["detail"]["type"],
        "string"
    );
    assert_eq!(
        schemas["domain.InlineUnion"]["oneOf"][0]["properties"]["data"]["$ref"],
        "#/components/schemas/domain.InlinePayload"
    );
}
