pub mod probe;

use probe::Probe;
use std::{env, fs, io};

fn main() -> io::Result<()> {
    for path in env::args().skip(1) {
        let bytes = fs::read(&path)?;
        let verdict = match serde_json::from_slice::<Probe>(&bytes) {
            Ok(model) => {
                let wire = serde_json::to_value(&model)?;
                // These samples can drop ignored or absent fields, but each emitted
                // value must retain its original label and integer precision.
                let input: serde_json::Value = serde_json::from_slice(&bytes)?;
                for (key, value) in wire.as_object().expect("Probe must encode an object") {
                    assert_eq!(input.get(key), Some(value), "{path}: changed {key}");
                }
                let decoded = serde_json::from_value::<Probe>(wire)?;
                assert_eq!(decoded, model, "round trip failed for {path}");
                "accept"
            }
            Err(_) => "reject",
        };
        println!("{verdict} {path}");
    }
    Ok(())
}
