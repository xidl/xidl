use super::*;
use crate::error::IdlcError;

#[test]
fn test_import_json_schema() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("schema.json");
    let schema = serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "TestSchema",
        "type": "object",
        "properties": {
            "id": { "type": "integer", "format": "int64" },
            "name": { "type": "string", "description": "The name" }
        },
        "required": ["id"],
        "$defs": {
            "Status": {
                "type": "string",
                "enum": ["active", "inactive"]
            }
        }
    });
    fs::write(&input_path, serde_json::to_string(&schema).unwrap()).unwrap();

    import_openapi(&input_path, dir.path()).unwrap();

    let idl_path = dir.path().join("schema.idl");
    let idl = fs::read_to_string(idl_path).unwrap();

    xidl_parser::parser::parser_text(&idl).expect("generated JSON Schema IDL must parse");
    assert!(
        idl.contains("enum Status {\n    active,\n    inactive,\n};\n"),
        "{idl}"
    );
    assert!(
        idl.contains(
            "struct TestSchema {\n    int64 id;\n    /// The name\n    @optional\n    string name;\n};\n"
        ),
        "{idl}"
    );
}

#[test]
fn test_import_openapi_with_refs_and_digit_prefixed_schemas() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("petstore.json");
    let doc = serde_json::json!({
        "openapi": "3.1.0",
        "info": { "title": "petstore", "version": "1.0.0" },
        "servers": [{ "url": "https://api.example.com" }],
        "components": {
            "schemas": {
                "123_item": {
                    "type": "object",
                    "required": ["meta", "type", "module"],
                    "properties": {
                        "meta": { "$ref": "#/components/schemas/42_meta" },
                        "1st-field": { "type": "string" },
                        "type": { "type": ["string", "null"] },
                        "module": { "type": "string" }
                    }
                },
                "42_meta": {
                    "type": "object",
                    "properties": {
                        "count": { "type": "integer", "format": "int32" },
                        "tags": { "type": "array", "items": { "type": "string" } }
                    }
                },
                "AliasMeta": {
                    "$ref": "#/components/schemas/42_meta"
                }
            },
            "parameters": {
                "LimitParam": {
                    "name": "limit",
                    "in": "query",
                    "required": false,
                    "schema": { "type": "integer", "format": "uint32" }
                }
            },
            "requestBodies": {
                "CreateItem": {
                    "content": {
                        "application/json": {
                            "schema": { "$ref": "#/components/schemas/123_item" }
                        }
                    }
                }
            }
        },
        "paths": {
            "/items/{id}": {
                "post": {
                    "operationId": "create-item",
                    "parameters": [
                        {
                            "name": "id",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        { "$ref": "#/components/parameters/LimitParam" }
                    ],
                    "requestBody": { "$ref": "#/components/requestBodies/CreateItem" }
                }
            }
        }
    });
    fs::write(&input_path, serde_json::to_string(&doc).unwrap()).unwrap();

    import_openapi(&input_path, dir.path()).unwrap();

    let idl = fs::read_to_string(dir.path().join("petstore.idl")).unwrap();
    xidl_parser::parser::parser_text(&idl).expect("generated OpenAPI IDL must parse");
    assert!(
        idl.starts_with(
            "#pragma xidlc package petstore\n#pragma xidlc version 1.0.0\n\
             #pragma xidlc service https://api.example.com api\n\n"
        ),
        "{idl}"
    );
    assert!(
        idl.contains(
            "struct _123Item {\n    @optional\n    @rename(\"1st-field\")\n    string _1st_field;\n    _42Meta meta;\n    @rename(\"module\")\n    string module_;\n    @optional\n    string type;\n};\n"
        ),
        "{idl}"
    );
    assert!(
        idl.contains(
            "struct _42Meta {\n    @optional\n    int32 count;\n    @optional\n    sequence<string> tags;\n};\n"
        ),
        "{idl}"
    );
    assert!(idl.contains("typedef _42Meta AliasMeta;\n"), "{idl}");
    assert!(
        idl.contains(
            "interface Api {\n    @post(path = \"/items/{id}\")\n    void create_item(\n        @path string id,\n        @query @optional uint32 limit,\n        @body _123Item body\n    );\n};\n"
        ),
        "{idl}"
    );
}

#[test]
fn test_import_openapi_rejects_invalid_input_path() {
    let dir = tempfile::tempdir().unwrap();

    for invalid in [Path::new(""), Path::new("/"), Path::new("..")] {
        let err = import_openapi(invalid, dir.path()).unwrap_err();
        match err {
            IdlcError::Fmt(message) => {
                assert!(
                    message.contains("invalid openapi input path"),
                    "unexpected error message: {message}"
                );
            }
            other => panic!("expected IdlcError::Fmt, got {other:?}"),
        }
    }
}

#[test]
fn test_import_openapi_rejects_invalid_json() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("broken.json");
    fs::write(&input_path, "{ not valid json").unwrap();

    let err = import_openapi(&input_path, dir.path()).unwrap_err();
    match err {
        IdlcError::Fmt(message) => {
            assert!(
                message.contains("failed to parse openapi"),
                "unexpected error message: {message}"
            );
        }
        other => panic!("expected IdlcError::Fmt, got {other:?}"),
    }
}

#[test]
fn test_resolve_ref_and_fix_ident_edge_cases() {
    assert_eq!(resolve_ref_name("#/components/schemas/123_pet"), "_123Pet");
    assert_eq!(resolve_ref_name("plain_name"), "PlainName");
    assert_eq!(resolve_ref_name("#/components/schemas/"), "empty");
    assert_eq!(fix_ident(""), "empty");
    assert_eq!(fix_ident("9lives"), "_9lives");
    // Rust-only keywords stay unescaped in language-neutral IDL.
    assert_eq!(fix_ident("match"), "match");
    assert_eq!(fix_ident("type"), "type");
    // IDL reserved keywords are escaped for valid IDL output.
    assert_eq!(fix_ident("module"), "module_");
    assert_eq!(fix_ident("in"), "in_");
    assert_eq!(fix_ident("default"), "default_");
}
