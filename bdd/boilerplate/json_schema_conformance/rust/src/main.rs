pub mod json_schema_conformance;

use json_schema_conformance::Probe;
use std::{env, fs, io};

fn main() -> io::Result<()> {
    for path in env::args().skip(1) {
        let bytes = fs::read(&path)?;
        // The scenario checks JSON syntax first. A long fixed array can also
        // produce serde_json's "trailing characters" error during typed decoding.
        let valid = serde_json::from_slice::<Probe>(&bytes).is_ok();
        let verdict = if valid { "accept" } else { "reject" };
        println!("{verdict} {path}");
    }
    Ok(())
}
