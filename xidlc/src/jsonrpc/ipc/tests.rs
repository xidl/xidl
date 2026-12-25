use super::*;

struct Echo;

impl Codegen for Echo {
    fn get_engine_version(&self) -> Result<String, RpcError> {
        Ok("^0.92".to_string())
    }

    fn get_properties(&self) -> Result<ParserProperties, RpcError> {
        let mut props = ParserProperties::new();
        props.insert("k".to_string(), serde_json::json!("v"));
        Ok(props)
    }

    fn generate(
        &self,
        input: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> Result<Vec<Artifact>, RpcError> {
        let _ = input;
        Ok(vec![Artifact::new_file(ArtifactFile {
            path,
            content: props
                .get("k")
                .cloned()
                .unwrap_or(serde_json::Value::Null)
                .to_string(),
        })])
    }
}

fn handle_line(handler: &dyn Codegen, line: &str) -> String {
    let request: RpcRequest = serde_json::from_str(line).unwrap();
    let response = dispatch(handler, request);
    serde_json::to_string(&response).unwrap()
}

#[test]
fn dispatches_unary_methods() {
    let handler = Echo;
    let version = handle_line(&handler, r#"{"id":1,"method":"get_engine_version"}"#);
    assert!(version.contains(r#""result":"^0.92""#), "{version}");

    let props = handle_line(&handler, r#"{"id":2,"method":"get_properties"}"#);
    assert!(props.contains(r#""k":"v""#), "{props}");
}

#[test]
fn dispatches_generate_with_tagged_payload() {
    let handler = Echo;
    let request = serde_json::json!({
        "id": 7,
        "method": "generate",
        "params": {
            "input": {"kind": "RpcHir", "value": []},
            "path": "a.idl",
            "props": {"k": "v"},
        }
    });
    let response = handle_line(&handler, &request.to_string());
    assert!(response.contains(r#""id":7"#), "{response}");
    assert!(response.contains("a.idl"), "{response}");
}

#[test]
fn reports_unknown_method() {
    let handler = Echo;
    let response = handle_line(&handler, r#"{"id":3,"method":"nope"}"#);
    assert!(response.contains("method not found"), "{response}");
}

#[test]
fn artifact_round_trips_through_json() {
    let artifact = Artifact::new_file(ArtifactFile {
        path: "x.rs".to_string(),
        content: "fn main() {}".to_string(),
    });
    let encoded = serde_json::to_string(&artifact).unwrap();
    assert!(encoded.contains(r#""kind":"File""#), "{encoded}");
    let decoded: Artifact = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.try_as_file().unwrap().path, "x.rs");
}

#[test]
fn mismatched_artifact_and_input_variants_return_rpc_error() {
    let file = Artifact::new_file(ArtifactFile {
        path: "a.rs".into(),
        content: String::new(),
    });
    assert!(file.try_as_hir().is_err());
    assert!(file.try_as_rest_hir().is_err());
    assert!(file.try_as_jsonrpc_hir().is_err());
    assert!(file.clone().try_into_hir().is_err());
    assert!(file.clone().try_into_rest_hir().is_err());
    assert!(file.clone().try_into_jsonrpc_hir().is_err());
    assert_eq!(file.try_into_file().unwrap().path, "a.rs");

    let rpc_input = CodegenInput::new_rpc_hir(xidl_parser::hir::Specification(vec![]));
    assert!(rpc_input.clone().try_into_rest_hir().is_err());
    assert!(rpc_input.clone().try_into_jsonrpc_hir().is_err());
    assert!(rpc_input.clone().try_into_compilation().is_err());
    assert!(rpc_input.try_into_rpc_hir().is_ok());
}

struct Report;

impl Linter for Report {
    fn get_engine_version(&self) -> Result<String, RpcError> {
        Ok("*".to_owned())
    }

    fn lint(
        &self,
        compilation: crate::jsonrpc::CompilationInput,
    ) -> Result<Vec<LintDiagnostic>, RpcError> {
        assert_eq!(compilation.format, crate::jsonrpc::COMPILATION_FORMAT);
        assert!(compilation.units.is_empty());
        Ok(vec![LintDiagnostic {
            unit_id: "app".into(),
            code: "sample".into(),
            severity: xidl_parser::diagnostic::Severity::Warning,
            message: "detail".into(),
            span: Some(1..4),
            location: None,
            suggestion: None,
        }])
    }
}

#[test]
fn linter_accepts_ndjson_and_preserves_request_ids() -> Result<(), Box<dyn std::error::Error>> {
    let input = br#"
        {"id":1,"method":"get_engine_version"}
        not-json
        {"id":2,"method":"lint","params":{}}
        {"id":3,"method":"generate"}
        {"id":4,"method":"lint","params":{"compilation":{"format":1,"units":[]}}}
    "#;
    let mut output = Vec::new();
    utils::serve(input.as_slice(), &mut output, |request| {
        request.dispatch_lint(&Report)
    })?;
    let rows = serde_json::Deserializer::from_slice(&output)
        .into_iter::<serde_json::Value>()
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], serde_json::json!({"id":1,"result":"*"}));
    for (row, id) in rows[1..4].iter().zip([0, 2, 3]) {
        assert_eq!(row["id"], id);
        assert!(row["error"]["message"].is_string());
        assert!(row.get("result").is_none());
    }
    assert_eq!(rows[4]["id"], 4);
    let finding = &rows[4]["result"][0];
    assert_eq!(
        finding,
        &serde_json::json!({
            "unit_id":"app","code":"sample","severity":"warning","message":"detail",
            "span":{"start":1,"end":4}
        })
    );
    let decoded: LintDiagnostic = serde_json::from_value(finding.clone())?;
    assert_eq!(serde_json::to_value(decoded)?, *finding);
    Ok(())
}

#[test]
fn ipc_idl_contract_parses_cleanly() {
    let source = include_str!("../ipc.idl");
    xidl_parser::parser::parser_text(source).expect("ipc.idl must parse cleanly");
}
