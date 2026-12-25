//! End-to-end coverage for `import` compilation units.
//!
//! Each fixture is a directory of IDL files generated into a temporary output
//! directory, so the tests exercise import resolution, recursive generation and
//! type imports without touching the network.

mod import_validation;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use xidlc::driver::{ArgsGenerate, Driver};

/// Creates an empty fixture directory unique to this test.
fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "xidlc-import-{name}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&path).expect("create fixture dir");
    path
}

/// Writes `content` to `path`, creating parent directories.
fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create fixture parent");
    }
    fs::write(path, content).expect("write fixture");
}

/// Generates `lang` for `files` into `out_dir`.
fn generate(lang: &str, out_dir: &Path, files: Vec<PathBuf>) -> Result<(), String> {
    Driver::run(generation_args(lang, out_dir, files)).map_err(|err| err.to_string())
}

/// Common arguments for generating a fixture with optional target settings.
fn generation_args(lang: &str, out_dir: &Path, files: Vec<PathBuf>) -> ArgsGenerate {
    ArgsGenerate {
        lang: lang.to_string(),
        out_dir: out_dir.to_string_lossy().into_owned(),
        client: false,
        server: false,
        dry_run: false,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
        files,
    }
}

const TIMESTAMP_ENTRY: &str = r#"
#pragma xidlc package timestamp

@version
enum ApiVersions {
    @rename("1.0") v1,
    @rename("2.0") v2,
};

struct Instant {
    string at;
    @added(ApiVersions::v2)
    @optional string monotonic;
};
"#;

const APP_SOURCE: &str = r#"
#pragma xidlc package app

import "timestamp";
import "metrics";

struct Event {
    timestamp::v1::Instant at;
};
"#;

const BOUND_APP_SOURCE: &str = r#"
#pragma xidlc package app

import "timestamp@v1";

struct Event {
    timestamp::Instant at;
};
"#;

#[test]
fn an_imported_unit_is_generated_next_to_its_importer() {
    let root = temp_dir("rust");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("timestamp/index.idl"), TIMESTAMP_ENTRY);
    write(
        &root.join("metrics/index.idl"),
        "struct Counter { string name; };\n",
    );
    write(&app, APP_SOURCE);

    generate("rust", &out, vec![app]).expect("generation succeeds");

    let importer = fs::read_to_string(out.join("app.rs")).expect("app.rs");
    assert!(
        importer.contains("use crate::timestamp;"),
        "app.rs: {importer}"
    );
    assert!(
        importer.contains("pub at: timestamp::v1::Instant"),
        "app.rs: {importer}"
    );
    assert!(
        !importer.contains("use crate::metrics;"),
        "an unreferenced import adds no use statement: {importer}"
    );

    let unit = fs::read_to_string(out.join("timestamp.rs")).expect("timestamp.rs");
    assert!(unit.contains("pub mod v1"), "timestamp.rs: {unit}");
    assert!(unit.contains("pub mod v2"), "timestamp.rs: {unit}");
    assert!(
        unit.contains("pub monotonic: Option<String>"),
        "the imported unit keeps every version: {unit}"
    );
    assert!(
        out.join("metrics.rs").is_file(),
        "every imported unit is generated"
    );
}

#[test]
fn an_import_cycle_fails_the_run() {
    let root = temp_dir("cycle");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("other.idl"), "import \"app.idl\";\n");
    write(&app, "import \"other.idl\";\n");

    let err = generate("rust", &out, vec![app]).expect_err("cycle is rejected");
    assert!(err.contains("cyclic import"), "error: {err}");
}

#[test]
fn a_missing_import_fails_the_run() {
    let root = temp_dir("missing");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&app, "import \"nowhere.idl\";\n");

    let err = generate("rust", &out, vec![app]).expect_err("missing target is rejected");
    assert!(err.contains("nowhere.idl"), "error: {err}");
}

#[test]
fn an_import_that_binds_a_version_qualifies_its_references() {
    let root = temp_dir("bound-version");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("timestamp/index.idl"), TIMESTAMP_ENTRY);
    write(&app, BOUND_APP_SOURCE);

    generate("rust", &out, vec![app]).expect("generation succeeds");

    let importer = fs::read_to_string(out.join("app.rs")).expect("app.rs");
    assert!(
        importer.contains("pub at: timestamp::v1::Instant"),
        "app.rs: {importer}"
    );
}

#[test]
fn typescript_reexports_the_units_a_file_references() {
    let root = temp_dir("typescript");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("timestamp/index.idl"), TIMESTAMP_ENTRY);
    write(&app, BOUND_APP_SOURCE);

    generate("ts", &out, vec![app]).expect("generation succeeds");

    let types = fs::read_to_string(out.join("app.d.ts")).expect("app.d.ts");
    assert!(
        types.contains("import * as timestamp from \"./timestamp\";\nexport { timestamp };"),
        "app.d.ts: {types}"
    );
    assert!(
        types.contains("at: timestamp.v1.Instant"),
        "app.d.ts: {types}"
    );
    let zod = fs::read_to_string(out.join("app.zod.ts")).expect("app.zod.ts");
    assert!(
        zod.contains("import * as timestamp from \"./timestamp.zod\";\nexport { timestamp };"),
        "app.zod.ts: {zod}"
    );
}

#[test]
fn go_mirrors_the_unit_path_and_qualifies_the_reference() {
    let root = temp_dir("go");
    let out = root.join("out");
    let app = root.join("main.idl");
    write(
        &root.join("pkg/timestamp.idl"),
        "struct Instant { string at; };\n",
    );
    write(
        &app,
        "#pragma xidlc package app\n\nimport \"pkg/timestamp.idl\";\n\n\
         struct Event {\n    timestamp::Instant at;\n};\n",
    );

    generate("go", &out, vec![app]).expect("generation succeeds");

    let unit = fs::read_to_string(out.join("pkg/timestamp.go")).expect("pkg/timestamp.go");
    assert!(unit.contains("package pkg"), "pkg/timestamp.go: {unit}");
    let importer = fs::read_to_string(out.join("main.go")).expect("main.go");
    assert!(
        importer.contains("import (\n\t\"pkg\""),
        "main.go: {importer}"
    );
    assert!(importer.contains("pkg.Instant"), "main.go: {importer}");
}

#[test]
fn openapi_references_an_imported_unit_by_document() {
    let root = temp_dir("openapi");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("timestamp/index.idl"), TIMESTAMP_ENTRY);
    write(
        &app,
        "#pragma xidlc package app\n\nimport \"timestamp\";\n\ninterface Clock {\n    \
         @get(path = \"/now\")\n    timestamp::v1::Instant now();\n};\n",
    );

    generate("openapi", &out, vec![app]).expect("generation succeeds");

    let document = fs::read_to_string(out.join("openapi_app.json")).expect("openapi_app.json");
    assert!(
        document.contains("openapi_timestamp.v1.json#/components/schemas/v1.Instant"),
        "openapi_app.json: {document}"
    );
    assert!(
        out.join("openapi_timestamp.v1.json").is_file(),
        "the imported unit keeps its own document"
    );
}

#[test]
fn selected_versions_keep_imported_schemas() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    let app = root.join("app.idl");
    let dep = root.join("dep.idl");
    write(
        &dep,
        "@version enum V { v1, v2 }; struct One { string s; };",
    );
    write(
        &app,
        r#"@version enum V { v1, v2 }; import "dep.idl"; struct Two { dep::v2::One item; };"#,
    );

    let mut single = generation_args("openapi", &root.join("single"), vec![app.clone()]);
    single.api_version = Some("v1".into());
    // An imported unit may also be listed explicitly among the roots.
    let mut multiple = generation_args("openapi", &root.join("multiple"), vec![dep, app]);
    multiple.api_versions = Some("v1".into());
    for args in [single, multiple] {
        let out = PathBuf::from(&args.out_dir);
        Driver::run(args)?;
        assert!(!out.join("openapi_app.v2.json").exists());
        let app: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("openapi_app.v1.json"))?)?;
        let reference = &app["components"]["schemas"]["v1.Two"]["properties"]["item"]["$ref"];
        assert_eq!(reference, "openapi_dep.v2.json#/components/schemas/v2.One");
        let imported: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("openapi_dep.v2.json"))?)?;
        assert!(imported.pointer("/components/schemas/v2.One").is_some());
    }
    Ok(())
}

#[test]
fn invalid_root_selection_leaves_no_import_files() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let app = root.path().join("app.idl");
    let out = root.path().join("out");
    write(&root.path().join("dep.idl"), "@version enum V { v2 };");
    write(&app, r#"@version enum V { v1 }; import "dep.idl";"#);
    let mut args = generation_args("openapi", &out, vec![app]);
    args.api_version = Some("v2".into());
    let error = Driver::run(args).expect_err("v2 is not a root version");
    assert!(error.to_string().contains("v2"), "{error}");
    assert_eq!(fs::read_dir(out)?.count(), 0);
    Ok(())
}

#[test]
fn openrpc_references_an_imported_unit_by_document() {
    let root = temp_dir("openrpc");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("timestamp/index.idl"), TIMESTAMP_ENTRY);
    write(
        &app,
        "#pragma xidlc package app\n\nimport \"timestamp\";\n\ninterface Clock {\n    \
         timestamp::v1::Instant now();\n};\n",
    );

    generate("openrpc", &out, vec![app]).expect("generation succeeds");

    let document = fs::read_to_string(out.join("openrpc_app.json")).expect("openrpc_app.json");
    assert!(
        document.contains("openrpc_timestamp.v1.json#/components/schemas/v1.Instant"),
        "openrpc_app.json: {document}"
    );
}

#[test]
fn go_rest_imports_the_unit_package() {
    let root = temp_dir("go-rest");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(
        &root.join("pkg/types.idl"),
        "struct Instant { string at; };\n",
    );
    write(
        &app,
        "#pragma xidlc package app\n\nimport \"pkg/types.idl\";\n\ninterface Clock {\n    \
         @get(path = \"/now\")\n    types::Instant now();\n};\n",
    );

    let mut args = generation_args("go-rest", &out, vec![app]);
    args.server = true;
    Driver::run(args).expect("generation succeeds");

    let source = fs::read_to_string(out.join("app_http.go")).expect("app_http.go");
    assert!(source.contains("import ("), "app_http.go: {source}");
    assert!(source.contains("\"pkg\""), "app_http.go: {source}");
    assert!(source.contains("pkg.Instant"), "app_http.go: {source}");
}

#[test]
fn an_include_at_a_version_splices_that_version() {
    let root = temp_dir("versioned-include");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(&root.join("types.idl"), TIMESTAMP_ENTRY);
    write(
        &app,
        "#pragma xidlc package app\n\n#include \"types.idl@v1\"\n\n\
         struct Event {\n    v1::Instant at;\n};\n",
    );

    generate("rust", &out, vec![app]).expect("generation succeeds");

    let source = fs::read_to_string(out.join("app.rs")).expect("app.rs");
    assert!(source.contains("pub mod v1"), "app.rs: {source}");
    assert!(!source.contains("pub mod v2"), "app.rs: {source}");
    assert!(!source.contains("monotonic"), "app.rs: {source}");
}

#[test]
fn axum_imports_are_preserved_when_only_declared_models_reference_them() {
    let root = temp_dir("axum-models");
    let out = root.join("out");
    let app = root.join("app.idl");
    write(
        &root.join("catalog/index.idl"),
        "enum State { pending, complete }; struct Record { State state; };",
    );
    write(
        &app,
        r#"import "catalog";
        struct Archive { sequence<catalog::Record> records; };
        interface Health { @get(path="/health") boolean read(); };"#,
    );
    let mut args = generation_args("rust-axum", &out, vec![app]);
    args.client = true;
    args.server = true;
    Driver::run(args).expect("model-only import generation");
    let importer = fs::read_to_string(out.join("app.rs")).expect("app models");
    assert!(importer.contains("use crate::catalog;"), "{importer}");
    assert!(
        importer.contains("pub records: Vec<catalog::Record>"),
        "{importer}"
    );
    let dependency = fs::read_to_string(out.join("catalog.rs")).expect("imported models");
    assert!(dependency.contains("pub struct Record"), "{dependency}");
    assert!(dependency.contains("pub enum State"), "{dependency}");
}
