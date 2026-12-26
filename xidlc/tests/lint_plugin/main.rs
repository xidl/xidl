//! Exercise the public CLI and a real external executable over stdio.
#![cfg(feature = "cli")]

use serde_json::{Value, json};
use std::env;
use std::fs;
use std::process::{Command, Output};
use tempfile::TempDir;
use xidlc::jsonrpc::LintParams;

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

struct Fixture(TempDir);

impl Fixture {
    fn new() -> TestResult<Self> {
        let dir = tempfile::tempdir()?;
        let executable = |name: &str| {
            dir.path()
                .join(format!("xidl-{name}{}", env::consts::EXE_SUFFIX))
        };
        let fixture_src =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lint_plugin/fixture.rs");
        let built = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--edition=2024")
            .arg(fixture_src)
            .arg("-o")
            .arg(executable("first"))
            .output()?;
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        for name in ["second", "incompatible"] {
            fs::copy(executable("first"), executable(name))?;
        }
        fs::write(
            dir.path().join("types.idl"),
            "struct Item { string name; };",
        )?;
        fs::write(
            dir.path().join("app.idl"),
            r#"import "types.idl";
interface Items { @get(path="/items") types::Item list(); };"#,
        )?;
        Ok(Self(dir))
    }

    fn run(&self, args: &[&str], response: Value) -> TestResult<Output> {
        fs::write(self.0.path().join("requests.log"), "")?;
        let path = env::var_os("PATH").ok_or("missing PATH")?;
        let paths = std::iter::once(self.0.path().to_owned()).chain(env::split_paths(&path));
        Ok(Command::new(env!("CARGO_BIN_EXE_xidlc"))
            .current_dir(self.0.path())
            .env("PATH", env::join_paths(paths)?)
            .env("LINT_RESPONSE", response.to_string())
            .arg("lint")
            .args(args)
            .output()?)
    }

    fn requests(&self) -> TestResult<String> {
        Ok(fs::read_to_string(self.0.path().join("requests.log"))?)
    }
}

#[test]
fn external_linters_share_one_compilation_and_follow_cli_order() -> TestResult<()> {
    let fixture = Fixture::new()?;
    let findings = json!([
        {"unit_id":"app","code":"sample","severity":"warning","message":"detail",
            "span":{"start":20,"end":21},"suggestion":"fix it"},
        {"unit_id":"types","code":"symbol","severity":"warning","message":"check",
            "location":"Item::name"},
        {"unit_id":"unknown","code":"missing","severity":"warning","message":"unmapped"}
    ]);
    let output = fixture.run(
        &[
            "--plugin",
            "first",
            "--plugin",
            "second",
            "--protocol",
            "http",
            "app.idl",
        ],
        findings.clone(),
    )?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("app.idl:2:1: warning[sample]: detail\n  help: fix it"),
        "{stderr}"
    );
    assert!(
        stderr.contains("types.idl (Item::name): warning[symbol]: check"),
        "{stderr}"
    );
    assert!(
        stderr.contains("unknown: warning[missing]: unmapped"),
        "{stderr}"
    );

    let log = fixture.requests()?;
    let frames: Vec<_> = log
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    assert_eq!(frames.len(), 6, "{log}");
    let mut payloads = Vec::new();
    for (index, name) in ["xidl-first", "xidl-second"].into_iter().enumerate() {
        let offset = index * 3;
        assert_eq!(frames[offset].0, name);
        assert_eq!(
            serde_json::from_str::<Value>(frames[offset].1)?["method"],
            "get_engine_version"
        );
        let call: Value = serde_json::from_str(frames[offset + 1].1)?;
        assert_eq!(call["method"], "lint");
        assert_eq!(frames[offset + 2], (name, "EOF"));
        payloads.push(call["params"].clone());
    }
    assert_eq!(payloads[0], payloads[1]);
    let params: LintParams = serde_json::from_value(payloads.remove(0))?;
    let units = params.compilation.units;
    assert_eq!(units.len(), 2);
    assert_eq!(units[0].id, "types");
    assert!(!units[0].is_root);
    assert_eq!(units[1].id, "app");
    assert!(units[1].is_root);
    assert_eq!(units[1].imports[0].prefix, "types");
    assert!(units.iter().all(|unit| unit.inputs[0].input.is_rest_hir()));

    let output = fixture.run(
        &["--plugin", "first", "--deny", "warnings", "app.idl"],
        findings,
    )?;
    assert_eq!(output.status.code(), Some(1));
    assert!(fixture.requests()?.contains(r#""kind":"RpcHir""#));
    let error = json!([{"unit_id":"types","code":"e","severity":"error","message":"bad"}]);
    let output = fixture.run(
        &["--plugin", "first", "--protocol", "jsonrpc", "types.idl"],
        error,
    )?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr)?.contains("types.idl: error[e]: bad"));
    assert!(fixture.requests()?.contains(r#""kind":"JsonRpcHir""#));
    Ok(())
}

#[test]
fn built_in_errors_skip_plugins_and_bad_handshakes_skip_lint() -> TestResult<()> {
    let fixture = Fixture::new()?;
    fs::write(
        fixture.0.path().join("bad.idl"),
        "struct Bad { sequence<long, 0> values; };",
    )?;
    let output = fixture.run(&["--plugin", "first", "app.idl", "bad.idl"], json!([]))?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr)?.contains("semantic-error"));
    assert!(fixture.requests()?.is_empty());

    let output = fixture.run(&["--plugin", "incompatible", "app.idl"], json!([]))?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr)?.contains("not compatible with engine requirement"));
    assert_eq!(fixture.requests()?.lines().count(), 1);

    let output = fixture.run(&["--plugin", "missing-xidl-fixture", "app.idl"], json!([]))?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr)?.contains("cannot find plugin: missing-xidl-fixture"));
    Ok(())
}

#[test]
fn external_linters_render_json_and_sarif_reports() -> TestResult<()> {
    let fixture = Fixture::new()?;
    let findings = json!([
        {"unit_id":"app","code":"sample","severity":"warning","message":"detail",
            "span":{"start":20,"end":29},"suggestion":"fix it"},
        {"unit_id":"types","code":"symbol","severity":"warning","message":"check",
            "location":"Item::name"},
        {"unit_id":"unknown","code":"missing","severity":"error","message":"unmapped"}
    ]);

    let json_output = fixture.run(
        &[
            "--plugin",
            "first",
            "--protocol",
            "http",
            "--format",
            "json",
            "app.idl",
        ],
        findings.clone(),
    )?;
    assert_eq!(json_output.status.code(), Some(1));
    assert!(json_output.stderr.is_empty());
    let json_doc: Value = serde_json::from_slice(&json_output.stdout)?;
    assert_eq!(json_doc["schema_version"], 1);
    let diags = json_doc["diagnostics"]
        .as_array()
        .ok_or("missing diagnostics")?;
    assert_eq!(diags.len(), 3);
    assert_eq!(diags[0]["file"], "app.idl");
    assert_eq!(diags[0]["code"], "sample");
    assert_eq!(diags[0]["severity"], "warning");
    assert_eq!(diags[0]["message"], "detail");
    assert_eq!(diags[0]["line"], 2);
    assert_eq!(diags[0]["column"], 1);
    assert_eq!(diags[0]["end_line"], 2);
    assert_eq!(diags[0]["end_column"], 10);
    assert_eq!(diags[0]["suggestion"], "fix it");
    assert_eq!(diags[1]["file"], "types.idl");
    assert_eq!(diags[1]["location"], "Item::name");
    assert!(diags[1].get("line").is_none());
    assert_eq!(diags[2]["file"], "unknown");
    assert_eq!(diags[2]["severity"], "error");
    assert_eq!(diags[2]["code"], "missing");

    let sarif_output = fixture.run(
        &[
            "--plugin",
            "first",
            "--plugin",
            "second",
            "--protocol",
            "http",
            "--format",
            "sarif",
            "app.idl",
        ],
        findings,
    )?;
    assert_eq!(sarif_output.status.code(), Some(1));
    assert!(sarif_output.stderr.is_empty());
    let sarif_doc: Value = serde_json::from_slice(&sarif_output.stdout)?;
    assert_eq!(sarif_doc["version"], "2.1.0");
    assert_eq!(
        sarif_doc["runs"][0]["tool"]["driver"]["rules"],
        json!([{"id": "sample"}, {"id": "symbol"}, {"id": "missing"}])
    );
    let results = sarif_doc["runs"][0]["results"]
        .as_array()
        .ok_or("missing sarif results")?;
    assert_eq!(results.len(), 6);
    assert_eq!(&results[0..3], &results[3..6]);
    assert_eq!(results[0]["message"]["text"], "detail");
    assert_eq!(results[0]["properties"]["suggestion"], "fix it");
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "app.idl"
    );
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["region"],
        json!({"startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 10})
    );
    assert!(results[1].get("properties").is_none());
    assert_eq!(
        results[1]["locations"][0]["logicalLocations"][0],
        json!({"name": "name", "fullyQualifiedName": "Item::name"})
    );
    assert_eq!(results[2]["level"], "error");
    assert!(results[2].get("properties").is_none());
    assert!(
        results[2]["locations"][0]["physicalLocation"]
            .get("region")
            .is_none()
    );

    let warn_only = json!([
        {"unit_id":"app","code":"advisory","severity":"warning","message":"note"}
    ]);
    let warn_ok = fixture.run(
        &["--plugin", "first", "--format", "json", "app.idl"],
        warn_only.clone(),
    )?;
    assert_eq!(warn_ok.status.code(), Some(0));
    assert!(warn_ok.stderr.is_empty());
    let warn_ok_doc: Value = serde_json::from_slice(&warn_ok.stdout)?;
    assert_eq!(warn_ok_doc["diagnostics"][0]["code"], "advisory");

    let warn_denied = fixture.run(
        &[
            "--plugin", "first", "--deny", "warnings", "--format", "json", "app.idl",
        ],
        warn_only,
    )?;
    assert_eq!(warn_denied.status.code(), Some(1));
    assert!(warn_denied.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&warn_denied.stdout)?,
        warn_ok_doc
    );
    Ok(())
}
