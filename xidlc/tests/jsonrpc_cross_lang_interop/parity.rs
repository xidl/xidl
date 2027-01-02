use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde_json::Value;
use xidlc::driver::Generator;

pub(crate) struct CodegenBundle {
    pub(crate) ts_source: String,
    pub(crate) go_files: BTreeMap<String, String>,
    pub(crate) rust_source: String,
    pub(crate) openrpc_doc: Value,
}

impl CodegenBundle {
    pub(crate) fn generate(idl_source: &str) -> Self {
        let props = Self::default_props();

        let ts_files = Generator::new("typescript-jsonrpc".to_string())
            .generate_from_idl(idl_source, Path::new("interop.idl"), props.clone())
            .expect("generate typescript-jsonrpc");
        assert_eq!(ts_files.len(), 1);
        assert_eq!(ts_files[0].path(), "interop.ts");
        let ts_source = ts_files[0].content().to_string();
        xidlc::fmt::format_typescript_source(&ts_source)
            .expect("generated TypeScript JSON-RPC must parse cleanly");

        let go_raw = Generator::new("go-jsonrpc".to_string())
            .generate_from_idl(idl_source, Path::new("interop.idl"), props.clone())
            .expect("generate go-jsonrpc");
        let go_files: BTreeMap<String, String> = go_raw
            .into_iter()
            .map(|f| (f.path().to_string(), f.content().to_string()))
            .collect();
        assert!(go_files.contains_key("interop.go"));
        assert!(go_files.contains_key("interop_jsonrpc.go"));

        let rust_files = Generator::new("rust-jsonrpc".to_string())
            .generate_from_idl(idl_source, Path::new("interop.idl"), props.clone())
            .expect("generate rust-jsonrpc");
        assert!(!rust_files.is_empty(), "expected rust-jsonrpc artifacts");
        let rust_source = rust_files
            .into_iter()
            .map(|f| f.content().to_string())
            .collect::<Vec<_>>()
            .join("\n");

        let openrpc_files = Generator::new("openrpc".to_string())
            .generate_from_idl(idl_source, Path::new("interop.idl"), HashMap::new())
            .expect("generate openrpc");
        let openrpc_raw = openrpc_files
            .into_iter()
            .find(|f| f.path().ends_with(".json"))
            .expect("openrpc json output")
            .content()
            .to_string();
        let openrpc_doc: Value =
            serde_json::from_str(&openrpc_raw).expect("valid OpenRPC JSON document");

        Self {
            ts_source,
            go_files,
            rust_source,
            openrpc_doc,
        }
    }

    fn default_props() -> HashMap<String, Value> {
        HashMap::from([
            ("enable_metadata".to_string(), Value::Bool(true)),
            ("enable_client".to_string(), Value::Bool(true)),
            ("enable_server".to_string(), Value::Bool(true)),
        ])
    }
}

pub(crate) struct ParityVerifier<'a> {
    bundle: &'a CodegenBundle,
}

impl<'a> ParityVerifier<'a> {
    pub(crate) fn new(bundle: &'a CodegenBundle) -> Self {
        Self { bundle }
    }

    pub(crate) fn verify_all(&self) {
        let expected_unary = Self::expected_unary_methods();
        let expected_streams = Self::expected_stream_methods();

        self.verify_openrpc_methods_and_schemas(&expected_unary, &expected_streams);
        self.verify_rust_ast_parity(&expected_unary, &expected_streams);
        self.verify_ts_and_go_method_tables(&expected_unary, &expected_streams);
    }

    fn expected_unary_methods() -> BTreeSet<&'static str> {
        BTreeSet::from([
            "interop.Hub.get_attribute_active_profile",
            "interop.Hub.set_attribute_active_profile",
            "interop.Hub.get_attribute_schema_version",
            "interop.Hub.get_attribute_stage",
            "interop.Hub.set_attribute_stage",
            "interop.Hub.get_attribute_locked_token",
            "interop.Hub.record_audit",
            "interop.Hub.drain_audits",
            "interop.Hub.inspect_envelope",
            "interop.Hub.resolve_alias",
            "interop.Hub.try_lookup",
            "interop.Hub.mutate_budget",
        ])
    }

    fn expected_stream_methods() -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("interop.Hub.watch_attribute_stage", "server"),
            ("interop.Hub.watch_attribute_locked_token", "server"),
            ("interop.Hub.stream_samples", "server"),
            ("interop.Hub.stream_alerts", "server"),
            ("interop.Hub.ingest_samples", "client"),
            ("interop.Hub.summarize_tags", "client"),
            ("interop.Hub.find_first_positive", "client"),
            ("interop.Hub.converse", "bidi"),
            ("interop.Hub.transform_tokens", "bidi"),
        ])
    }

    fn verify_openrpc_methods_and_schemas(
        &self,
        expected_unary: &BTreeSet<&str>,
        expected_streams: &BTreeMap<&str, &str>,
    ) {
        let doc = &self.bundle.openrpc_doc;
        assert_eq!(doc["info"]["title"], "interop");
        assert_eq!(doc["info"]["version"], "1.0.0");

        let methods = doc["methods"].as_array().expect("OpenRPC methods array");
        let mut seen = BTreeMap::<String, &Value>::new();
        for method in methods {
            let name = method["name"].as_str().expect("method name").to_string();
            assert_eq!(method["paramStructure"], "by-name");
            assert!(
                seen.insert(name.clone(), method).is_none(),
                "duplicate OpenRPC method `{name}` (forward declaration must not duplicate)"
            );
        }

        let mut all_expected: BTreeSet<&str> = expected_unary.clone();
        all_expected.extend(expected_streams.keys().copied());
        let actual_names: BTreeSet<&str> = seen.keys().map(String::as_str).collect();
        assert_eq!(actual_names, all_expected, "OpenRPC method set diverged");

        for name in expected_unary {
            assert!(
                seen[*name].get("x-xidl-stream").is_none(),
                "unary method `{name}` must not carry x-xidl-stream"
            );
        }
        for (name, mode) in expected_streams {
            let ext = &seen[*name]["x-xidl-stream"];
            assert_eq!(
                ext["mode"].as_str(),
                Some(*mode),
                "stream mode mismatch for `{name}`"
            );
            assert_eq!(ext["codec"].as_str(), Some("json"));
            assert_eq!(ext["delivery"].as_str(), Some("direct"));
        }

        // Verify optional vs required params & response object schemas match wire contract.
        let try_lookup = seen["interop.Hub.try_lookup"];
        assert!(
            try_lookup["result"]["schema"]["properties"]["found"].is_object(),
            "try_lookup must wrap single @optional out in `{{\"found\": ...}}` schema"
        );
        assert!(
            try_lookup["result"]["schema"].get("required").is_none(),
            "try_lookup `found` output is @optional and must allow `{{}}` omission"
        );

        let transform = seen["interop.Hub.transform_tokens"];
        assert!(
            transform["result"]["schema"]["properties"]["return"].is_object(),
            "single-return @bidi_stream must wrap items in `{{\"return\": ...}}`"
        );

        let stream_samples = seen["interop.Hub.stream_samples"];
        assert_eq!(
            stream_samples["result"]["schema"]["$ref"], "#/components/schemas/interop.MetricSample",
            "single-return @server_stream must emit raw item frames without wrapper"
        );

        let schemas = &doc["components"]["schemas"];
        assert!(schemas["interop.MetricSample"]["properties"]["value"].is_object());
        assert!(schemas["interop.Envelope"]["properties"]["samples"].is_object());
        assert!(schemas["interop.QuotaExceeded"]["properties"]["account"].is_object());
        assert!(schemas["interop.ValidationFault"]["properties"]["field"].is_object());
    }

    fn verify_rust_ast_parity(
        &self,
        expected_unary: &BTreeSet<&str>,
        expected_streams: &BTreeMap<&str, &str>,
    ) {
        let parsed = syn::parse_file(&self.bundle.rust_source)
            .expect("generated rust-jsonrpc source must parse as valid Rust");
        let rendered = prettyplease::unparse(&parsed);

        assert_eq!(
            rendered.matches("pub trait Hub").count(),
            1,
            "forward interface declaration must not duplicate Rust trait"
        );

        for unary in expected_unary {
            let quoted = format!("\"{unary}\"");
            assert!(
                rendered.contains(&quoted),
                "rust-jsonrpc missing unary wire method {quoted}"
            );
        }
        for stream in expected_streams.keys() {
            let quoted = format!("\"{stream}\"");
            assert!(
                rendered.contains(&quoted),
                "rust-jsonrpc missing stream wire method {quoted}"
            );
        }

        // Verify @rename("metric_key") and optional serde skip_serializing_if parity.
        assert!(rendered.contains("metric_key"));
        assert!(rendered.contains("Option::is_none"));
    }

    fn verify_ts_and_go_method_tables(
        &self,
        expected_unary: &BTreeSet<&str>,
        expected_streams: &BTreeMap<&str, &str>,
    ) {
        let ts = &self.bundle.ts_source;
        let go_rpc = &self.bundle.go_files["interop_jsonrpc.go"];
        let go_models = &self.bundle.go_files["interop.go"];

        assert!(go_models.contains("`json:\"metric_key\" xjson:\"metric_key\"`"));
        assert!(ts.contains("metric_key: string;"));

        for code in ["-32700", "-32600", "-32601", "-32602", "-32603", "-32000"] {
            assert!(ts.contains(code), "TS missing error code {code}");
            assert!(go_rpc.contains(code), "Go missing error code {code}");
        }

        for method in expected_unary.iter().chain(expected_streams.keys()) {
            assert!(
                ts.contains(method),
                "typescript-jsonrpc missing wire method `{method}`"
            );
            assert!(
                go_rpc.contains(method),
                "go-jsonrpc missing wire method `{method}`"
            );
        }
    }
}
