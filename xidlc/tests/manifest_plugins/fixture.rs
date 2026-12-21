//! Stdio plugin used by the manifest plugin tests.
//!
//! The log sits beside the executable so the test can see which binary ran
//! without changing the process environment.

use std::env;
use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let exe = env::current_exe()?;
    let stem = exe
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("plugin");
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(exe.with_extension("log"))?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let method = field(&line, "method").unwrap_or_default();
        let id = field(&line, "id").unwrap_or_else(|| "0".to_string());
        writeln!(log, "{stem}\t{method}")?;
        if matches!(
            method.as_str(),
            "get_engine_version" | "get_properties" | "lint" | "generate"
        ) {
            let result = match method.as_str() {
                "get_engine_version" => r#""*""#,
                "get_properties" => "{}",
                "lint" => "[]",
                _ => {
                    r#"[{"kind":"File","value":{"path":"docs.txt","content":"from-plugin\n"}}]"#
                }
            };
            println!(r#"{{"id":{id},"result":{result}}}"#);
        } else {
            println!(r#"{{"id":{id},"error":{{"code":-32601,"message":"unknown method"}}}}"#);
        }
        io::stdout().flush()?;
    }
    Ok(())
}

/// Value of the first `"<key>":` field, without surrounding quotes.
fn field(line: &str, key: &str) -> Option<String> {
    let marker = format!("\"{key}\":");
    let start = line.find(&marker)? + marker.len();
    let rest = line[start..].trim_start();
    if let Some(rest) = rest.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(rest[..end].to_string());
    }
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}
