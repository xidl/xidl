//! Public generation contracts for the standalone JSON Schema target.
#![cfg(feature = "gen-json-schema")]

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use xidlc::driver::{ArgsGenerate, Driver, Generator, JSON_SCHEMA_ID_PROPERTY};
use xidlc::generate_from_source;

const CONTRACT: &str = r#"
    @version enum DocFormat { @rename("1") v1, @rename("2") v2 };
    struct Rule {
        string id;
        @removed(DocFormat::v2) string pattern;
        @added(DocFormat::v2) sequence<string> patterns;
        @added(DocFormat::v2) @optional string note;
    };
    struct Document { string id; string title; sequence<Rule> rules; };
"#;

fn identifier(template: &str) -> HashMap<String, Value> {
    HashMap::from([(JSON_SCHEMA_ID_PROPERTY.to_owned(), json!(template))])
}

#[test]
fn filenames_use_members_while_identifiers_use_wire_values() {
    let files = Generator::new("json-schema".into())
        .generate_from_idl(
            CONTRACT,
            Path::new("doc.idl"),
            identifier("https://schemas.example.com/doc/{version}"),
        )
        .unwrap();
    let documents: BTreeMap<_, Value> = files
        .iter()
        .map(|file| (file.path(), serde_json::from_str(file.content()).unwrap()))
        .collect();
    insta::assert_json_snapshot!(documents);
}

#[test]
fn version_selection_encodes_the_wire_value_as_a_single_uri_component() {
    let mut props = identifier("https://example.org/{version}");
    props.insert("api_version".into(), json!("版本 +/%;="));
    let files = generate_from_source(
        "json-schema",
        include_str!("openapi/version_parameter_cookie.idl"),
        props,
    )
    .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path(), "input.v2.schema.json");
    let doc: Value = serde_json::from_str(files[0].content()).unwrap();
    assert_eq!(
        doc["$id"],
        "https://example.org/%E7%89%88%E6%9C%AC%20%2B%2F%25%3B%3D"
    );
    assert!(doc["$defs"]["business.Item"].is_object());
}

#[test]
fn identifier_validation_respects_the_contract_timeline() {
    let plain = "module v2 { struct Item { string example; }; };";
    let files = generate_from_source("json-schema", plain, identifier("urn:example:doc")).unwrap();
    assert_eq!(files[0].path(), "input.schema.json");
    let doc: Value = serde_json::from_str(files[0].content()).unwrap();
    assert_eq!(doc["$id"], "urn:example:doc");
    assert_eq!(
        doc["$defs"]["v2.Item"]["properties"]["example"]["type"],
        "string"
    );

    for (input, template, hint) in [
        (CONTRACT, "https://example.org/doc", "requires {version}"),
        (plain, "https://example.org/{version}", "unversioned"),
        (
            CONTRACT,
            "https://example.org/{unit}/{version}",
            "placeholder",
        ),
        (plain, "https://example.org/{id", "placeholder"),
        (plain, "https://example.org/doc#type", "fragment"),
        (plain, "bad URI", "URI"),
        (plain, "", "empty"),
    ] {
        let error = generate_from_source("json-schema", input, identifier(template))
            .err()
            .expect("invalid identifier");
        assert!(error.to_string().contains(hint), "{template}: {error}");
    }
}

#[test]
fn imports_choose_the_foreign_version_and_ambiguous_ids_write_nothing() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("app.idl");
    let dependency = root.path().join("models.idl");
    let out = root.path().join("out");
    fs::write(
        &dependency,
        r#"
        @version enum Releases { previous, current };
        module demo { struct Item { string id; }; };
    "#,
    )
    .unwrap();
    fs::write(
        &input,
        r#"
        import "models.idl@current";
        struct Basket { models::current::demo::Item item; };
    "#,
    )
    .unwrap();
    let request = ArgsGenerate {
        lang: "json-schema".into(),
        out_dir: out.to_string_lossy().into(),
        files: vec![input],
        client: false,
        server: false,
        mock: false,
        dry_run: false,
        api_version: None,
        api_versions: None,
        openapi_version: None,
    };
    let error = Driver::run_with_props(request.clone(), identifier("urn:app")).unwrap_err();
    assert!(
        error.to_string().contains("imported unit 'models'"),
        "{error}"
    );
    assert!(!out.exists() || fs::read_dir(&out).unwrap().next().is_none());
    let mut multiple = request.clone();
    let other = root.path().join("other.idl");
    fs::write(&other, "struct Other { string name; };").unwrap();
    multiple.files = vec![dependency, other];
    let error = Driver::run_with_props(multiple, identifier("urn:only")).unwrap_err();
    assert!(error.to_string().contains("single input unit"), "{error}");
    assert!(!out.exists() || fs::read_dir(&out).unwrap().next().is_none());

    Driver::run(request).unwrap();
    let read = |name: &str| {
        serde_json::from_str::<Value>(&fs::read_to_string(out.join(name)).unwrap()).unwrap()
    };
    let doc = read("app.schema.json");
    assert!(doc.get("$id").is_none());
    assert_eq!(
        doc["$defs"]["Basket"]["properties"]["item"]["$ref"],
        "models.current.schema.json#/$defs/demo.Item"
    );
    assert!(read("models.current.schema.json")["$defs"]["demo.Item"].is_object());
}

// Compare against the snapshot-pinned OpenAPI output, changing only the reference base
// and the projected version prefix. Only schema objects own keywords, not property maps.
fn expected_schema(value: &mut Value, prefix: &str) {
    let Some(schema) = value.as_object_mut() else {
        return;
    };
    for key in schema.keys() {
        assert!(
            !matches!(
                key.as_str(),
                "discriminator" | "xml" | "example" | "externalDocs"
            ) && !key.starts_with("x-"),
            "OpenAPI-only keyword {key}"
        );
    }
    if let Some(Value::String(reference)) = schema.get_mut("$ref") {
        let name = reference.strip_prefix("#/components/schemas/").unwrap();
        *reference = format!("#/$defs/{}", name.strip_prefix(prefix).unwrap_or(name));
    }
    for (key, child) in schema {
        match key.as_str() {
            "properties" => child
                .as_object_mut()
                .unwrap()
                .values_mut()
                .for_each(|item| expected_schema(item, prefix)),
            "allOf" | "anyOf" | "oneOf" => child
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .for_each(|item| expected_schema(item, prefix)),
            "additionalProperties" | "unevaluatedProperties" | "items" => {
                expected_schema(child, prefix)
            }
            _ => {}
        }
    }
}

#[test]
fn every_projection_matches_the_openapi_schema_fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let openapi = fs::read_dir(root.join("tests/openapi"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "idl"));
    let versions = fs::read_dir(root.join("../bdd/features/data"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|file| file.to_str())
                .is_some_and(|file| {
                    file.ends_with(".idl")
                        && (file.starts_with("versioned_")
                            || matches!(
                                file,
                                "stream_versions.idl"
                                    | "borrowed_responses.idl"
                                    | "version_diff.idl"
                                    | "version_map_declarations.idl"
                            ))
                })
        });
    for path in openapi.chain(versions) {
        let source = fs::read_to_string(&path).unwrap();
        let generate = |lang: &str| {
            Generator::new(lang.into())
                .generate_from_idl(&source, &path, HashMap::new())
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
        };
        let api = generate("openapi");
        let schemas = generate("json-schema");
        assert_eq!(api.len(), schemas.len(), "{}", path.display());
        for (api, standalone) in api.iter().zip(&schemas) {
            let api_name = api
                .path()
                .strip_prefix("openapi_")
                .unwrap()
                .strip_suffix(".json")
                .unwrap();
            let stem = path.file_stem().unwrap().to_str().unwrap();
            let version = api_name.strip_prefix(stem).unwrap().trim_start_matches('.');
            let prefix = if version.is_empty() {
                String::new()
            } else {
                format!("{version}.")
            };
            assert_eq!(standalone.path(), format!("{api_name}.schema.json"));
            let doc: Value = serde_json::from_str(standalone.content()).unwrap();
            let api: Value = serde_json::from_str(api.content()).unwrap();
            let definitions = doc["$defs"].as_object().unwrap();
            assert!(doc.get("$id").is_none());
            let components = &api["components"]["schemas"];
            for (name, schema) in definitions {
                let mut expected = components[format!("{prefix}{name}")].clone();
                expected_schema(&mut expected, &prefix);
                assert_eq!(*schema, expected, "{}: {name}", standalone.path());
            }
            if let Some(components) = components.as_object() {
                for name in components.keys().filter(|name| *name != "Error") {
                    assert!(
                        definitions.contains_key(name.strip_prefix(&prefix).unwrap_or(name)),
                        "{}: missing {name}",
                        standalone.path()
                    );
                }
            }
        }
    }
}
