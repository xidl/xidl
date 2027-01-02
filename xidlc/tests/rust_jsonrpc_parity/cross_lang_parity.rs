use std::collections::HashMap;
use std::path::Path;

use crate::generate_rust_jsonrpc_file;

#[cfg(all(feature = "gen-openrpc", feature = "gen-typescript-jsonrpc"))]
#[test]
fn rust_jsonrpc_wire_method_and_field_names_align_with_openrpc_and_typescript_jsonrpc() {
    let source = r#"
        module telemetry {
            struct Sample {
                string sensor_id;
                double reading;
            };

            exception SensorOffline {
                string sensor_id;
                @optional string detail;
            };

            interface Collector {
                Sample latest(in string sensor_id, @optional in boolean calibrated)
                    raises(SensorOffline);

                long calibrate(in string sensor_id, inout double offset, out string token);

                @oneway
                void push_sample(in Sample sample);

                @server_stream
                Sample subscribe_samples(in string zone);

                @server_stream
                void subscribe_named(in string zone, out Sample sample);

                @client_stream
                long ingest(in Sample sample);

                @bidi_stream
                void duplex_sync(in Sample inbound, out Sample outbound);

                @server_stream
                attribute string active_profile;
            };
        };
    "#;

    let rust_code = generate_rust_jsonrpc_file(source, "telemetry.idl", HashMap::new());

    let openrpc_files = xidlc::driver::Generator::new("openrpc".to_string())
        .generate_from_idl(source, Path::new("telemetry.idl"), HashMap::new())
        .expect("generate openrpc");
    let openrpc: serde_json::Value =
        serde_json::from_str(openrpc_files[0].content()).expect("parse openrpc json");

    let ts_files = xidlc::driver::Generator::new("typescript-jsonrpc".to_string())
        .generate_from_idl(source, Path::new("telemetry.idl"), HashMap::new())
        .expect("generate typescript-jsonrpc");
    let ts_code = ts_files[0].content();

    let methods = openrpc["methods"].as_array().expect("openrpc methods");
    assert_eq!(methods.len(), 10);
    for method in methods {
        let rpc_name = method["name"].as_str().expect("method name");
        assert_eq!(method["paramStructure"], "by-name");
        assert!(
            rust_code.contains(&format!("\"{rpc_name}\"")),
            "rust-jsonrpc missing OpenRPC method `{rpc_name}`"
        );
        assert!(
            ts_code.contains(&format!("'{rpc_name}'"))
                || ts_code.contains(&format!("\"{rpc_name}\"")),
            "typescript-jsonrpc missing OpenRPC method `{rpc_name}`"
        );

        let is_stream = method.get("x-xidl-stream").is_some();
        let stream_mode = method["x-xidl-stream"]["mode"].as_str().unwrap_or_default();

        if (!is_stream || stream_mode == "server")
            && let Some(params) = method["params"].as_array()
        {
            for param in params {
                let param_wire = param["name"].as_str().expect("openrpc param name");
                assert!(
                    rust_code.contains(&format!("#[serde(rename = \"{param_wire}\")]")),
                    "rust-jsonrpc missing param serde wire rename `{param_wire}` for `{rpc_name}`"
                );
                assert!(
                    ts_code.contains(param_wire),
                    "typescript-jsonrpc missing param `{param_wire}` for `{rpc_name}`"
                );
            }
        }

        if (!is_stream || stream_mode == "client" || stream_mode == "server")
            && let Some(props) = method["result"]["schema"]["properties"].as_object()
        {
            for result_wire in props.keys() {
                assert!(
                    rust_code.contains(&format!("#[serde(rename = \"{result_wire}\")]")),
                    "rust-jsonrpc missing result wire key `{result_wire}` for `{rpc_name}`"
                );
            }
        }
    }

    assert!(
        rust_code.contains("pub const ERROR_NAME: &'static str = \"SensorOffline\""),
        "rust-jsonrpc must emit matching exception ERROR_NAME"
    );
    assert!(
        ts_code.contains("errorName = 'SensorOffline'")
            || ts_code.contains("errorName = \"SensorOffline\""),
        "typescript-jsonrpc must emit matching exception errorName"
    );
}
