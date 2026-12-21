#![cfg(feature = "gen-openapi")]

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

const BILLING: &str = include_str!("../../bdd/features/data/versioned_billing.idl");

fn generate(target: &str, version: Option<&str>) -> Vec<xidlc::driver::File> {
    let props = version
        .map(|version| HashMap::from([("api_version".into(), version.into())]))
        .unwrap_or_default();
    xidlc::driver::Generator::new(target.into())
        .generate_from_idl(BILLING, Path::new("versioned_billing.idl"), props)
        .expect("billing contract generation")
}

#[test]
fn selected_billing_openapi_preserves_every_frozen_contract() {
    let complete = generate("openapi", None);
    assert_eq!(complete.len(), 2);
    let documents: BTreeMap<_, serde_json::Value> = complete
        .iter()
        .map(|file| {
            (
                file.path().to_owned(),
                serde_json::from_str(file.content()).expect("generated OpenAPI JSON"),
            )
        })
        .collect();
    for (ident, wire_value) in [("v1", "2025-01-01"), ("v2", "2025-04-01")] {
        let expected_path = format!("openapi_versioned_billing.{ident}.json");
        let full = complete
            .iter()
            .find(|file| file.path() == expected_path)
            .expect("expected version document in complete history");
        for selector in [ident, wire_value] {
            let selected = generate("openapi", Some(selector));
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].path(), expected_path);
            assert_eq!(selected[0].content(), full.content());
        }
    }
    insta::assert_json_snapshot!("billing_openapi_contracts", documents);
}
