//! A standalone stdio peer. Record the actual wire frames so the test can
//! inspect them with serde_json without a second Cargo workspace or a shell.
use std::env;
use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let exe = env::current_exe()?;
    let name = exe
        .file_stem()
        .ok_or("missing plugin name")?
        .to_string_lossy();
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .open("requests.log")?;
    let mut lines = io::stdin().lock().lines();
    let version = if name == "xidl-incompatible" {
        "<0.0.0"
    } else {
        "*"
    };
    let response = env::var("LINT_RESPONSE")?;
    for (id, value) in [(1, format!(r#""{version}""#)), (2, response)] {
        let Some(line) = lines.next().transpose()? else {
            return Ok(());
        };
        writeln!(log, "{name}\t{line}")?;
        println!(r#"{{"id":{id},"result":{value}}}"#);
        io::stdout().flush()?;
    }
    if lines.next().transpose()?.is_none() {
        writeln!(log, "{name}\tEOF")?;
    }
    Ok(())
}
