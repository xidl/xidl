#![cfg(feature = "gen-go-rest")]

use std::{collections::HashMap, path::Path};
use xidlc::driver::Generator;

const MODEL: &str = "struct Item { string id; };";

#[test]
fn rejects_invalid_package_clauses_before_rendering() {
    for name in ["type", "2fa", "team/orders", "_", "\"\"", "Type", "a²"] {
        let source = format!("#pragma xidlc package {name}\n{MODEL}");
        let error = Generator::new("go-rest".into())
            .generate_from_idl(&source, Path::new("api.idl"), HashMap::new())
            .err()
            .expect("a package clause needs a non-blank Go identifier");
        let message = error.to_string();
        assert!(message.contains("Invalid Go package"), "{name}: {message}");
        assert!(message.contains("api.idl"), "{name}: {message}");
    }
}

#[test]
fn checks_the_package_derived_from_the_input_for_both_generators() {
    for target in ["go", "go-rest"] {
        let mut generator = Generator::new(target.into());
        let error = generator
            .generate_from_idl(MODEL, Path::new("type.idl"), HashMap::new())
            .err()
            .expect("the file stem is a keyword");
        assert!(error.to_string().contains("type"), "{error}");
        let files = generator
            .generate_from_idl(MODEL, Path::new("δίκη-api.idl"), HashMap::new())
            .expect("Go allows Unicode letters in normalized package names");
        assert!(
            files
                .iter()
                .any(|file| file.content().contains("package δίκη_api"))
        );
    }
}
