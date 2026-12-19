#![cfg(all(
    feature = "gen-rust",
    feature = "gen-rust-axum",
    feature = "gen-rust-axum-adapters",
    feature = "gen-rust-jsonrpc",
    feature = "gen-typescript",
    feature = "gen-typescript-rest",
    feature = "gen-typescript-rest-adapters",
    feature = "gen-go",
    feature = "gen-go-rest",
    feature = "gen-openapi",
    feature = "gen-openrpc"
))]

use std::{collections::HashMap, fs, path::Path, process::Command};
use xidlc::driver::{ArgsGenerate, Driver, Generator};

#[test]
fn bounded_strings_are_honored_across_every_target() {
    let source = r#"
        struct Limits {
            string<64> name;
            wstring<8> label;
            sequence<string, 5> tags;
            map<string<16>, string<32> > attrs;
        };
    "#;

    let openapi = Generator::new("openapi".into())
        .generate_from_idl(source, Path::new("limits.idl"), HashMap::new())
        .expect("openapi generation");
    let doc: serde_json::Value = serde_json::from_str(openapi[0].content()).unwrap();
    let props = &doc["components"]["schemas"]["Limits"]["properties"];
    assert_eq!(props["name"]["type"], "string");
    assert_eq!(props["name"]["maxLength"], 64);
    assert_eq!(props["label"]["type"], "string");
    assert_eq!(props["label"]["maxLength"], 8);
    assert_eq!(props["tags"]["maxItems"], 5);
    assert_eq!(props["attrs"]["additionalProperties"]["maxLength"], 32);

    let openrpc = Generator::new("openrpc".into())
        .generate_from_idl(
            r#"
            struct Limits { string<64> name; wstring<8> label; };
            interface Probe { Limits echo(in string<48> name); };
            "#,
            Path::new("limits.idl"),
            HashMap::new(),
        )
        .expect("openrpc generation");
    let rpc_doc: serde_json::Value = serde_json::from_str(openrpc[0].content()).unwrap();
    assert_eq!(
        rpc_doc["components"]["schemas"]["Limits"]["properties"]["name"]["maxLength"],
        64
    );
    assert_eq!(
        rpc_doc["components"]["schemas"]["Limits"]["properties"]["label"]["maxLength"],
        8
    );
    assert_eq!(
        rpc_doc["methods"][0]["params"][0]["schema"]["maxLength"],
        48
    );

    let rust = Generator::new("rust".into())
        .generate_from_idl(source, Path::new("limits.idl"), HashMap::new())
        .expect("plain rust generation");
    let rust_src = rust[0].content();
    let compact_rust: String = rust_src.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert!(rust_src.contains("::xidl_rust::BoundedString<64>"));
    assert!(rust_src.contains("::xidl_rust::BoundedString<8>"));
    assert!(rust_src.contains("::xidl_rust::BoundedVec<String, 5>"));
    assert!(compact_rust.contains(
        "::std::collections::BTreeMap<::xidl_rust::BoundedString<16>,::xidl_rust::BoundedString<32>"
    ));
    assert!(!rust_src.contains("xidl_rust_axum"));

    let ts = Generator::new("typescript".into())
        .generate_from_idl(source, Path::new("limits.idl"), HashMap::new())
        .expect("typescript generation");
    let zod = ts
        .iter()
        .find(|file| file.path().ends_with(".zod.ts"))
        .expect("zod output")
        .content();
    assert!(zod.contains("import { boundedString, xjson } from \"xidl-typescript-codec\";"));
    assert!(zod.contains("name: boundedString(64)"));
    assert!(zod.contains("label: boundedString(8)"));
    assert!(zod.contains("z.record(boundedString(16), boundedString(32))"));

    let go = Generator::new("go".into())
        .generate_from_idl(source, Path::new("limits.idl"), HashMap::new())
        .expect("go generation");
    let go_src = go[0].content();
    assert!(go_src.contains("\"github.com/xidl/xidl/golang/xidl-go\""));
    assert!(go_src.contains("xidlgo.BoundedString[xidlgo.N[xidlgo.D6, xidlgo.D4]]"));
    assert!(go_src.contains("xidlgo.BoundedString[xidlgo.D8]"));
    assert!(go_src.contains(
        "map[xidlgo.BoundedString[xidlgo.N[xidlgo.D1, xidlgo.D6]]]xidlgo.BoundedString[xidlgo.N[xidlgo.D3, xidlgo.D2]]"
    ));
}

#[test]
fn bounded_strings_honor_http_jsonrpc_and_version_adapter_targets() {
    let source = r#"
        @version enum V { v1, v2 };
        struct Profile {
            string<64> name;
            @added(V::v2) @optional wstring<12> bio;
        };
        interface Profiles {
            @post(path="/profiles/{slug}")
            Profile upsert(
                @path string<16> slug,
                @query string<32> tag,
                @header string<24> tenant,
                @cookie string<28> session,
                @body Profile profile
            );
        };
    "#;

    let axum = Generator::new("rust-axum".into())
        .generate_from_idl(
            source,
            Path::new("profiles.idl"),
            HashMap::from([
                ("enable_client".into(), true.into()),
                ("enable_server".into(), true.into()),
            ]),
        )
        .expect("rust-axum generation");
    let axum_src = axum[0].content();
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<64>"));
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<12>"));
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<16>"));
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<32>"));
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<24>"));
    assert!(axum_src.contains("::xidl_rust_axum::BoundedString<28>"));
    let compact_axum: String = axum_src.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert!(compact_axum.contains("header_str.parse()"));
    assert!(compact_axum.contains("value.parse()"));

    let rust_adapters = Generator::new("rust-axum-adapters".into())
        .generate_from_idl(source, Path::new("profiles.idl"), HashMap::new())
        .expect("rust-axum-adapters generation");
    assert!(
        rust_adapters[0]
            .content()
            .contains("::xidl_rust_axum::BoundedString<64>")
    );
    assert!(
        rust_adapters[0]
            .content()
            .contains("::xidl_rust_axum::BoundedString<12>")
    );

    let ts_rest = Generator::new("typescript-rest".into())
        .generate_from_idl(
            source,
            Path::new("profiles.idl"),
            HashMap::from([
                ("enable_client".into(), true.into()),
                ("enable_server".into(), true.into()),
            ]),
        )
        .expect("typescript-rest generation");
    let iface_zod = ts_rest
        .iter()
        .find(|file| file.path().ends_with(".iface.zod.ts"))
        .expect("iface zod output")
        .content();
    assert!(iface_zod.contains("boundedString(16, z.coerce.string())"));
    assert!(iface_zod.contains("boundedString(32, z.coerce.string())"));
    assert!(iface_zod.contains("boundedString(24, z.coerce.string())"));
    assert!(iface_zod.contains("boundedString(28, z.coerce.string())"));

    let ts_adapters = Generator::new("typescript-rest-adapters".into())
        .generate_from_idl(source, Path::new("profiles.idl"), HashMap::new())
        .expect("typescript-rest-adapters generation");
    let ts_adapter_src = ts_adapters[0].content();
    assert!(ts_adapter_src.contains("import { boundedString } from \"xidl-typescript-codec\";"));
    assert!(ts_adapter_src.contains("boundedString(64)"));
    assert!(ts_adapter_src.contains("boundedString(12)"));

    let jsonrpc = Generator::new("rust-jsonrpc".into())
        .generate_from_idl(
            "struct Msg { string<64> body; }; interface Echo { string<32> ping(in Msg msg); };",
            Path::new("echo.idl"),
            HashMap::new(),
        )
        .expect("rust-jsonrpc generation");
    let rpc_src = jsonrpc
        .iter()
        .map(|file| file.content())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rpc_src.contains("::xidl_jsonrpc::BoundedString<64>"));
    assert!(rpc_src.contains("::xidl_jsonrpc::BoundedString<32>"));
}

#[test]
fn unbounded_contracts_omit_bounded_string_runtime_imports() {
    let data_only = "struct Plain { string name; wstring bio; };";
    let rest_source = r#"
        struct Plain { string name; wstring bio; };
        interface PlainApi { @post(path="/plain") Plain echo(@body Plain value); };
    "#;

    let rust = Generator::new("rust".into())
        .generate_from_idl(data_only, Path::new("plain.idl"), HashMap::new())
        .expect("plain rust");
    let rust_src = rust[0].content();
    assert!(rust_src.contains("pub name: String"));
    assert!(rust_src.contains("pub bio: String"));
    assert!(!rust_src.contains("xidl_rust"));

    let ts = Generator::new("typescript".into())
        .generate_from_idl(data_only, Path::new("plain.idl"), HashMap::new())
        .expect("plain ts");
    let ts_zod = ts
        .iter()
        .find(|file| file.path().ends_with(".zod.ts"))
        .expect("plain zod")
        .content();
    assert!(ts_zod.contains("name: z.string()"));
    assert!(ts_zod.contains("bio: z.string()"));
    for file in &ts {
        assert!(!file.content().contains("boundedString"));
    }

    let go = Generator::new("go".into())
        .generate_from_idl(data_only, Path::new("plain.idl"), HashMap::new())
        .expect("plain go");
    let go_src = go[0].content();
    assert!(go_src.contains("Name"));
    assert!(go_src.contains("string"));
    assert!(!go_src.contains("xidl-go"));

    let openapi = Generator::new("openapi".into())
        .generate_from_idl(rest_source, Path::new("plain.idl"), HashMap::new())
        .expect("plain openapi");
    let doc: serde_json::Value = serde_json::from_str(openapi[0].content()).unwrap();
    assert_eq!(
        doc["components"]["schemas"]["Plain"]["properties"]["name"]["type"],
        "string"
    );
    assert!(!openapi[0].content().contains("maxLength"));
}

#[test]
fn imported_constants_resolve_string_bounds_across_targets() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("dep.idl"),
        "const unsigned long NAME_MAX = 64;",
    )
    .unwrap();
    fs::write(
        root.path().join("api.idl"),
        r#"
        import "dep.idl";
        struct Profile { string<dep::NAME_MAX> name; };
        interface Probe { @post(path="/profile") Profile echo(@body Profile value); };
        "#,
    )
    .unwrap();
    for (target, expected) in [
        ("rust-axum", "BoundedString<64>"),
        ("typescript-rest", "boundedString(64)"),
        ("openapi", "\"maxLength\": 64"),
        ("go-rest", "BoundedString[xidlgo.N[xidlgo.D6, xidlgo.D4]]"),
    ] {
        let output = root.path().join(target);
        Driver::run_with_props(
            ArgsGenerate {
                lang: target.into(),
                out_dir: output.to_string_lossy().into_owned(),
                files: vec![root.path().join("api.idl")],
                client: true,
                server: true,
                dry_run: false,
                mock: false,
                api_version: None,
                api_versions: None,
                openapi_version: None,
            },
            HashMap::new(),
        )
        .expect("imported string bound resolves in shared semantics");
        let rendered = fs::read_dir(output)
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            rendered.contains(expected),
            "{target} must retain imported string bound"
        );
    }
}

#[test]
fn generated_go_bounded_strings_compile_and_count_unicode_scalars() {
    let source = r#"
        struct Limits {
            string<3> name;
        };
    "#;
    let files = Generator::new("go".into())
        .generate_from_idl(source, Path::new("limits.idl"), HashMap::new())
        .expect("go generation");
    let golang_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("golang")
        .canonicalize()
        .expect("canonical golang root");
    let output = tempfile::tempdir().expect("Go temp dir");
    fs::write(
        output.path().join("go.mod"),
        format!(
            "module test\n\ngo 1.25.0\n\nrequire (\n\tgithub.com/xidl/xidl/golang/xidl-go v0.0.0\n\tgithub.com/xidl/xidl/golang/xidl-go-codec v0.0.0\n)\n\nreplace (\n\tgithub.com/xidl/xidl/golang/xidl-go => {}\n\tgithub.com/xidl/xidl/golang/xidl-go-codec => {}\n)\n",
            golang_root.join("xidl-go").display(),
            golang_root.join("xidl-go-codec").display(),
        ),
    )
    .expect("write go.mod");
    for file in files {
        let path = output.path().join(file.path());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, file.content()).expect("write generated Go");
    }
    fs::write(
        output.path().join("limits_test.go"),
        r#"package limits

import (
    "errors"
    xidlgo "github.com/xidl/xidl/golang/xidl-go"
    json "github.com/xidl/xidl/golang/xidl-go-codec"
    "testing"
)

func TestBoundedStringCodePoints(t *testing.T) {
    var ok Limits
    if err := json.Unmarshal([]byte(`{"name":"a\ud83d\ude80b"}`), &ok); err != nil {
        t.Fatalf("expected 3 code points to succeed, got %v", err)
    }
    if ok.Name != "a🚀b" {
        t.Fatalf("unexpected name: %q", ok.Name)
    }
    var tooLong Limits
    err := json.Unmarshal([]byte(`{"name":"a\ud83d\ude80bc"}`), &tooLong)
    var exceeded xidlgo.BoundExceeded
    if !errors.As(err, &exceeded) || exceeded.Collection != "string" || exceeded.Actual != 4 || exceeded.Maximum != 3 {
        t.Fatalf("expected BoundExceeded(string, 4, 3), got %v", err)
    }
}
"#,
    )
    .expect("write Go test");
    let result = Command::new("go")
        .args(["test", "-mod=mod", "."])
        .current_dir(output.path())
        .env("GOPROXY", "off")
        .env("GOCACHE", output.path().join("cache"))
        .output()
        .expect("run go test");
    assert!(
        result.status.success(),
        "generated Go bounded string test failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
