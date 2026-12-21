use super::{Driver, fs, generate, generation_args, write};

#[test]
fn discriminator_checks_promoted_keys_across_imports() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app.idl");
    write(
        &root.path().join("fields.idl"),
        r#"
        struct Base { @rename("kind") string source; };
        struct Fields : Base {};
    "#,
    );
    write(
        &root.path().join("middle.idl"),
        r#"
        import "fields.idl";
        struct Wrapper { @flatten fields::Fields fields; };
    "#,
    );
    let source = r#"
        import "middle.idl";
        @discriminator("kind") union Rule switch(long) { case 1: middle::Wrapper item; };
    "#;
    write(&app, source);
    let out = root.path().join("out");
    let error = generate("hir", &out, vec![app.clone()]).expect_err("inherited tag conflict");
    assert!(error.contains("wire key 'kind'"), "{error}");
    write(&app, &source.replace("kind", "tag"));
    generate("hir", &out, vec![app]).expect("independent tag");
}

#[test]
fn an_importer_can_reference_an_exported_discriminator_enum()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let out = root.path().join("out");
    let app = root.path().join("app.idl");
    write(
        &root.path().join("types.idl"),
        "enum Kind { plain }; union Payload switch (Kind) { case Kind::plain: string value; };",
    );
    write(
        &app,
        r#"import "types.idl"; struct Filter { types::Kind kind; };"#,
    );
    Driver::run(generation_args("openapi", &out, vec![app]))?;
    let consumer: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("openapi_app.json"))?)?;
    assert_eq!(
        consumer["components"]["schemas"]["Filter"]["properties"]["kind"]["$ref"],
        "openapi_types.json#/components/schemas/Kind"
    );
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("openapi_types.json"))?)?;
    assert_eq!(
        document["components"]["schemas"]["Kind"]["enum"],
        serde_json::json!(["plain"])
    );
    Ok(())
}

#[test]
fn a_flattened_map_uses_its_declaring_version_across_aliases()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let out = root.path().join("out");
    let app = root.path().join("app.idl");
    write(
        &root.path().join("types.idl"),
        "@version enum V { v1, v2 }; struct Label { string text; }; typedef map<string, Label> Labels;",
    );
    write(
        &root.path().join("middle.idl"),
        r#"import "types.idl"; typedef types::v2::Labels Tags;"#,
    );
    write(
        &app,
        r#"import "middle.idl";
        struct Product { middle::Tags named; @flatten middle::Tags tags; };"#,
    );
    Driver::run(generation_args("openapi", &out, vec![app]))?;
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("openapi_app.json"))?)?;
    let product = &document["components"]["schemas"]["Product"];
    let (file, pointer) = product["unevaluatedProperties"]["$ref"]
        .as_str()
        .and_then(|s| s.split_once('#'))
        .expect("map value reference");
    assert_eq!(file, "openapi_types.v2.json");
    let types: serde_json::Value = serde_json::from_slice(&fs::read(out.join(file))?)?;
    assert_eq!(
        types.pointer(pointer).expect("map value")["$ref"],
        "#/components/schemas/v2.Label"
    );
    assert_eq!(
        product["allOf"][0]["properties"]["named"]["$ref"],
        "openapi_middle.json#/components/schemas/Tags"
    );
    Ok(())
}
