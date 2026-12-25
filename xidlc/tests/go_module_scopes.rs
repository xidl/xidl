#![cfg(all(feature = "gen-go", feature = "gen-go-rest"))]

use std::{
    collections::BTreeMap,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use xidlc::driver::{ArgsGenerate, Driver, File, Generator};

fn generated(
    target: &str,
    source: &str,
    properties: HashMap<String, serde_json::Value>,
) -> Vec<File> {
    Generator::new(target.to_string())
        .generate_from_idl(source, Path::new("scopes.idl"), properties)
        .expect("generate scoped Go contract")
}

fn files_by_name(files: Vec<File>) -> BTreeMap<String, String> {
    files
        .into_iter()
        .map(|file| (file.path().to_string(), file.content().to_string()))
        .collect()
}

fn generate_package(target: &str, output: &Path, files: Vec<PathBuf>) -> Result<(), String> {
    Driver::run(ArgsGenerate {
        lang: target.into(),
        out_dir: output.to_string_lossy().into_owned(),
        client: true,
        server: true,
        dry_run: false,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
        files,
    })
    .map_err(|error| error.to_string())
}

#[test]
fn split_modules_snapshot_the_names_used_by_go_and_go_rest() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../bdd/features/data/go_scopes/api.idl");
    for target in ["go", "go-rest"] {
        let output = tempfile::tempdir().expect("Go scope output directory");
        generate_package(target, output.path(), vec![source.clone()])
            .expect("generate included and imported Go definitions");
        let mut files = BTreeMap::new();
        for name in ["api.go", "api_http.go", "sources/origin.go"] {
            let path = output.path().join(name);
            if path.exists() {
                files.insert(name, fs::read_to_string(path).expect("generated Go source"));
            }
        }
        assert!(
            !output.path().join("sources/origin_http.go").exists(),
            "a model-only import must not emit an empty HTTP file with unused imports"
        );
        let model = &files["api.go"];
        assert!(model.contains("Detail LedgerDetail"));
        assert!(model.contains("Root Detail"));
        assert!(model.contains("Origin sources.HttpApiDetail"));
        assert!(model.contains("InitialState sources.HTTPState = sources.HTTPStateReady"));
        assert!(model.contains("type LedgerEntriesView = LedgerDetail"));
        insta::assert_json_snapshot!(format!("split_module_{target}"), files);
    }
}

#[test]
fn interface_exports_survive_disabling_interface_methods() {
    let source = r#"
        module app {
            interface Api {
                typedef string Value;
                struct Detail { Value message; };
                exception Failure { Detail detail; };
                attribute Detail current;
                Detail read(in Detail value) raises(Failure);
            };
            struct Row { Api::Detail detail; };
        };
    "#;
    for enabled in [false, true] {
        let files = files_by_name(generated(
            "go",
            source,
            HashMap::from([("enable_interfaces".into(), enabled.into())]),
        ));
        let model = &files["scopes.go"];
        assert!(model.contains("type AppApiValue = string"));
        assert!(model.contains("Message AppApiValue"));
        assert!(model.contains("Detail AppApiDetail"));
        assert_eq!(model.contains("type AppApi interface"), enabled);
        insta::assert_json_snapshot!(format!("interface_exports_{enabled}"), files);
    }
}

#[test]
fn interface_types_keep_their_module_name() {
    let source = r#"
        module app {
            interface Api { void ping(); };
            struct Endpoint { Api service; };
        };
    "#;
    let files = files_by_name(generated("go", source, HashMap::new()));
    assert!(files["scopes.go"].contains("Service AppApi"));
}

#[test]
fn projected_versions_use_the_same_lexical_type_lookup() {
    let source = r#"
        @version enum V { v1, v2 };
        module outer {
            struct Detail { string message; };
            module inner {
                struct Entry {
                    Detail detail;
                    @added(V::v2) @optional string note;
                };
                @no_security interface Store {
                    @post(path="/entry") Entry save(@body Entry value);
                };
            };
        };
    "#;
    let files = files_by_name(generated(
        "go-rest",
        source,
        HashMap::from([
            ("enable_client".into(), true.into()),
            ("enable_server".into(), true.into()),
        ]),
    ));
    let model = &files["scopes.go"];
    for version in ["V1", "V2"] {
        assert!(model.contains(&format!("Detail {version}OuterDetail")));
        assert!(files["scopes_http.go"].contains(&format!("{version}OuterInnerEntry")));
    }
    insta::assert_json_snapshot!("projected_module_scopes", files);
}

#[test]
fn a_root_exception_is_not_rebound_to_an_import_prefix() {
    let root = tempfile::tempdir().expect("exception scope fixture");
    fs::create_dir(root.path().join("pkg")).expect("import directory");
    fs::write(
        root.path().join("pkg/left.idl"),
        "struct Other { string id; };",
    )
    .expect("imported model");
    let source = root.path().join("api.idl");
    fs::write(
        &source,
        r#"
        import "pkg/left.idl";
        module left {
            struct Detail { string message; };
            @http(409) exception Failure { Detail detail; };
        };
        @no_security interface Api {
            @get(path="/detail") string read() raises(::left::Failure);
        };
    "#,
    )
    .expect("local exception contract");
    let output = root.path().join("output");
    generate_package("go-rest", &output, vec![source])
        .expect("root reference selects the local exception");
    let http = fs::read_to_string(output.join("api_http.go")).expect("HTTP source");
    assert!(http.contains("*LeftFailure"));
    assert!(!http.contains("pkg.Failure"));
    assert!(
        !http.contains("\"pkg\""),
        "an unused import must stay unused"
    );
}

#[test]
fn manifest_paths_drive_both_output_and_imports() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    let dependency = root.path().join("dependency");
    fs::create_dir_all(project.join("nested")).unwrap();
    fs::create_dir(&dependency).unwrap();
    let manifest = project.join("xidl.toml");
    fs::write(
        &manifest,
        r#"name = "contract"
version = "1.0.0"
files = ["*.idl", "nested/*.idl"]

[dependencies]
clock = { path = "../dependency" }
"#,
    )
    .unwrap();
    fs::write(dependency.join("time.idl"), "struct Time { long tick; };").unwrap();
    fs::write(
        project.join("OrderInfo.idl"),
        r#"#pragma xidlc package order_info
        import "clock/time.idl";
        struct Order { time::Time at; };"#,
    )
    .unwrap();
    fs::write(
        project.join("api.idl"),
        r#"import "OrderInfo.idl";
        struct Entry { OrderInfo::Order item; };
        interface Entries { @get(path="/entry") OrderInfo::Order read(); };"#,
    )
    .unwrap();
    fs::write(
        project.join("nested/model.idl"),
        "struct Model { string id; };",
    )
    .unwrap();
    fs::write(
        project.join("nested/service.idl"),
        r#"import "model.idl";
        struct Value { model::Model value; };"#,
    )
    .unwrap();
    for target in ["go", "go-rest"] {
        let output = root.path().join(target);
        generate_package(target, &output, vec![manifest.clone()]).unwrap();
        let api = fs::read_to_string(output.join("api/api.go")).unwrap();
        assert!(
            api.contains("\"order_info\"") && api.contains("order_info.Order"),
            "{api}"
        );
        let model = fs::read_to_string(output.join("order_info/OrderInfo.go")).unwrap();
        assert!(
            model.contains("package order_info") && model.contains("clock.Time"),
            "{model}"
        );
        assert!(output.join("clock/time.go").is_file());
        assert!(output.join("nested/model.go").is_file());
        let nested = fs::read_to_string(output.join("nested/service.go")).unwrap();
        assert!(
            nested.contains("package nested") && !nested.contains("model.Model"),
            "{nested}"
        );
        if target == "go-rest" {
            let http = fs::read_to_string(output.join("api/api_http.go")).unwrap();
            assert!(http.contains("order_info.Order"), "{http}");
        }
    }
}

#[test]
fn sibling_imports_require_a_manifest_before_any_files_are_written() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("api.idl");
    fs::write(root.path().join("dep.idl"), "struct Item { long id; };").unwrap();
    fs::write(&entry, r#"import "dep.idl";"#).unwrap();
    for target in ["go", "go-rest"] {
        let output = tempfile::tempdir().unwrap();
        let error = generate_package(target, output.path(), vec![entry.clone()]).unwrap_err();
        for hint in ["dep.idl", "subdirectories", "#include", "xidl.toml"] {
            assert!(error.contains(hint), "{error}");
        }
        assert!(fs::read_dir(output.path()).unwrap().next().is_none());
    }
}

#[test]
fn manifest_roots_reject_blank_package_names_before_writing_files() {
    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("xidl.toml");
    fs::write(
        &manifest,
        "name = \"project\"\nversion = \"1.0.0\"\nfiles = [\"*.idl\"]\n",
    )
    .unwrap();
    fs::write(root.path().join("  .idl"), "struct Item { long id; };").unwrap();
    for target in ["go", "go-rest"] {
        let output = tempfile::tempdir().unwrap();
        let error = generate_package(target, output.path(), vec![manifest.clone()]).unwrap_err();
        assert!(error.contains("Invalid Go package"), "{target}: {error}");
        assert!(fs::read_dir(output.path()).unwrap().next().is_none());
    }
}

#[test]
fn go_rest_respects_a_standalone_pragma_and_reports_manifest_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("api.idl");
    fs::write(
        &entry,
        "#pragma xidlc package accounts\nstruct Account { string id; };",
    )
    .unwrap();
    fs::write(
        root.path().join("xidl.toml"),
        "name = \"project\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n",
    )
    .unwrap();
    let output = tempfile::tempdir().unwrap();
    generate_package("go-rest", output.path(), vec![entry]).unwrap();
    assert!(
        fs::read_to_string(output.path().join("api.go"))
            .unwrap()
            .contains("package accounts")
    );
    let error =
        generate_package("go-rest", output.path(), vec![root.path().to_owned()]).unwrap_err();
    assert!(
        error.contains("accounts") && error.contains("api.idl") && error.contains("pragma"),
        "{error}"
    );
}
