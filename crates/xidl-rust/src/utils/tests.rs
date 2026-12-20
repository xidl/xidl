use super::deserialize_closed;
use serde::Deserialize;
use serde_json::{from_str, from_value, json};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
struct Fields {
    #[serde(rename = "itemId")]
    id: u64,
}

#[derive(Debug)]
struct Item(Fields);

impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_closed(deserializer, &["itemId"]).map(Self)
    }
}

#[test]
fn closed_fields_reject_unknown_keys_without_claiming_siblings() {
    #[derive(Deserialize)]
    struct Entry {
        #[serde(flatten)]
        item: Item,
        #[serde(flatten)]
        counters: BTreeMap<String, u64>,
    }

    let value = json!({"itemId": u64::MAX, "views": 12});
    let error = from_value::<Item>(value.clone()).unwrap_err();
    assert!(error.to_string().contains("unknown field `views`"));
    let entry = from_value::<Entry>(value).unwrap();
    assert_eq!(entry.item.0.id, u64::MAX);
    assert_eq!(entry.counters, BTreeMap::from([("views".into(), 12)]));
}

#[test]
fn field_decoder_still_sees_duplicate_keys_and_invalid_values() {
    let error = from_str::<Item>(r#"{"itemId":1,"itemId":2}"#).unwrap_err();
    assert!(error.to_string().contains("duplicate field `itemId`"));
    assert!(from_str::<Item>(r#"{"itemId":-1}"#).is_err());
}

#[test]
fn closed_objects_require_a_map_and_all_required_fields() {
    let error = from_str::<Item>("[42]").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("expected an object with declared fields")
    );

    let error = from_str::<Item>("{}").unwrap_err();
    assert!(error.to_string().contains("missing field `itemId`"));
}
