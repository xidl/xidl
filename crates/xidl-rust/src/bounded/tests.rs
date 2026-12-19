use crate::{BoundExceeded, BoundedMap, BoundedString, BoundedVec};
use std::{borrow::Borrow, collections::BTreeMap};

#[test]
fn vector_rejects_growth_without_changing_the_value() {
    let mut values = BoundedVec::<_, 2>::try_from(vec![10]).unwrap();
    values.try_push(20).unwrap();
    let error = values.try_push(30).unwrap_err();
    assert_eq!(
        error,
        BoundExceeded {
            collection: "sequence",
            actual: 3,
            maximum: 2
        }
    );
    assert_eq!(values.as_ref(), &[10, 20]);
    assert_eq!(error.to_string(), "sequence length 3 exceeds maximum 2");
    assert_eq!(values.pop(), Some(20));
    values.try_push(30).unwrap();
    values.as_mut_slice()[0] = 40;
    assert_eq!(
        values.clone().map(|value| value.to_string()).into_inner(),
        ["40", "30"]
    );
    let rebuilt = BoundedVec::try_from_iter((&values).into_iter().copied()).unwrap();
    assert_eq!(values, rebuilt);
    assert_eq!(values.clone().into_iter().collect::<Vec<_>>(), [40, 30]);
    assert_eq!(Vec::from(values), [40, 30]);
    assert!(BoundedVec::<_, 2>::try_from_iter([1, 2, 3]).is_err());
    assert!(BoundedVec::<_, 2>::try_from(vec![1, 2, 3]).is_err());
    let mut empty = BoundedVec::<i32, 0>::default();
    assert!(empty.try_push(1).is_err());
    assert!(empty.is_empty());
    assert_eq!(empty.pop(), None);
}

#[test]
fn map_capacity_counts_keys_and_allows_replacement_and_slot_reuse() {
    let mut values = BoundedMap::<String, _, 1>::new();
    assert_eq!(values.try_insert("eu".into(), 10), Ok(None));
    assert_eq!(values.try_insert("eu".into(), 20), Ok(Some(10)));
    let error = values.try_insert("us".into(), 30).unwrap_err();
    assert_eq!(error.collection, "map");
    assert_eq!(error.actual, 2);
    assert_eq!(values.len(), 1);
    assert_eq!(values.get("eu"), Some(&20));
    *values.get_mut("eu").unwrap() += 1;
    assert_eq!(values.remove("eu"), Some(21));
    values.try_insert("us".into(), 30).unwrap();
    assert_eq!(
        values
            .clone()
            .map_values(|value| value.to_string())
            .into_inner(),
        BTreeMap::from([("us".into(), "30".into())])
    );
    let rebuilt = BoundedMap::<_, _, 1>::try_from(BTreeMap::from([("us".into(), 30)])).unwrap();
    assert_eq!(values, rebuilt);
    assert_eq!(
        (&values)
            .into_iter()
            .map(|(key, value)| (key.as_str(), *value))
            .collect::<Vec<_>>(),
        [("us", 30)]
    );
    assert_eq!(
        values.clone().into_iter().collect::<Vec<_>>(),
        [("us".into(), 30)]
    );
    assert_eq!(BTreeMap::from(values), BTreeMap::from([("us".into(), 30)]));
    assert!(BoundedMap::<_, _, 1>::try_from(BTreeMap::from([(1, 2), (3, 4)])).is_err());
    assert!(BoundedMap::<_, _, 1>::try_from_iter([(1, 2), (3, 4)]).is_err());
    let repeated = BoundedMap::<_, _, 1>::try_from_iter([(1, 2), (1, 3)]).unwrap();
    assert_eq!(repeated.get(&1), Some(&3));
    let mut empty = BoundedMap::<i32, i32, 0>::default();
    assert!(empty.try_insert(1, 2).is_err());
    assert!(empty.is_empty());
    assert_eq!(empty.get_mut(&1), None);
    assert_eq!(empty.remove(&1), None);
}

#[test]
fn string_counts_unicode_scalar_values_and_preserves_bound() {
    let mut value = BoundedString::<3>::try_from("a").unwrap();
    value.try_push('😀').unwrap();
    value.try_push_str("b").unwrap();
    assert_eq!(value.char_len(), 3);
    assert_eq!(value.len(), 6);
    assert_eq!(value.as_str(), "a😀b");
    assert_eq!(value.as_ref(), "a😀b");
    assert_eq!(Borrow::<str>::borrow(&value), "a😀b");
    assert_eq!(value.to_string(), "a😀b");
    assert!(value == *"a😀b");
    assert!(value == "a😀b");
    let owned = String::from("a😀b");
    assert!(value == owned);
    let error = value.try_push('!').unwrap_err();
    assert_eq!(
        error,
        BoundExceeded {
            collection: "string",
            actual: 4,
            maximum: 3
        }
    );
    assert_eq!(error.to_string(), "string length 4 exceeds maximum 3");
    assert!(value.try_push_str("cd").is_err());
    assert_eq!(value.as_str(), "a😀b");
    assert_eq!(value.pop(), Some('b'));
    assert_eq!(
        value.try_push_str("bc"),
        Err(BoundExceeded {
            collection: "string",
            actual: 4,
            maximum: 3
        })
    );
    assert_eq!(value.as_str(), "a😀");
    value.try_push('🚀').unwrap();
    value.try_push_str("").unwrap();
    assert_eq!(value.as_str(), "a😀🚀");
    assert_eq!(String::from(value.clone()), "a😀🚀");
    assert_eq!(value.into_inner(), "a😀🚀");

    let parsed: BoundedString<2> = "😀🚀".parse().unwrap();
    assert_eq!(parsed.char_len(), 2);
    assert_eq!(
        "😀🚀!".parse::<BoundedString<2>>().unwrap_err(),
        BoundExceeded {
            collection: "string",
            actual: 3,
            maximum: 2
        }
    );
    assert!(BoundedString::<2>::try_from(String::from("😀🚀")).is_ok());
    assert_eq!(
        BoundedString::<2>::try_from(String::from("😀🚀!")).unwrap_err(),
        BoundExceeded {
            collection: "string",
            actual: 3,
            maximum: 2
        }
    );

    let mut empty = BoundedString::<0>::default();
    empty.try_push_str("").unwrap();
    assert!(empty.try_push('a').is_err());
    assert!(empty.is_empty());
    assert_eq!(empty.pop(), None);
}

#[test]
fn serde_preserves_wire_shapes_and_checks_every_nested_bound() {
    type Groups = BoundedMap<BoundedString<2>, BoundedVec<i32, 2>, 2>;
    #[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq)]
    struct Batch {
        name: BoundedString<3>,
        days: [Groups; 2],
        retry: Option<BoundedVec<i32, 2>>,
    }
    let wire = r#"{"name":"a😀b","days":[{"eu":[1,2]},{}],"retry":[]}"#;
    let value: Batch = serde_json::from_str(wire).unwrap();
    assert_eq!(serde_json::to_string(&value).unwrap(), wire);
    assert_eq!(value.name, "a😀b");
    assert_eq!(value.days[0].get("eu").unwrap().as_ref(), &[1, 2]);
    for (invalid, expected) in [
        (
            r#"{"name":"a😀bc","days":[{"eu":[1,2]},{}],"retry":[]}"#,
            "string length 4 exceeds maximum 3",
        ),
        (
            r#"{"name":"ok","days":[{"eur":[1,2]},{}],"retry":[]}"#,
            "string length 3 exceeds maximum 2",
        ),
        (
            r#"{"name":"ok","days":[{"eu":[1,2,3]},{}],"retry":null}"#,
            "sequence length 3 exceeds maximum 2",
        ),
        (
            r#"{"name":"ok","days":[{"eu":[],"us":[],"jp":[]},{}],"retry":null}"#,
            "map length 3 exceeds maximum 2",
        ),
        (
            r#"{"name":"ok","days":[{},{}],"retry":[1,2,3]}"#,
            "sequence length 3 exceeds maximum 2",
        ),
        (
            r#"{"name":"ok","days":[{}],"retry":null}"#,
            "expected an array of length 2",
        ),
        (
            r#"{"name":"ok","days":[{},{}],"retry":["1"]}"#,
            "invalid type: string",
        ),
    ] {
        let error = serde_json::from_str::<Batch>(invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{invalid}: {error}");
    }
    let owned: BoundedString<2> =
        serde_json::from_value(serde_json::Value::String("😀🚀".into())).unwrap();
    assert_eq!(owned, "😀🚀");
    let owned_err =
        serde_json::from_value::<BoundedString<2>>(serde_json::Value::String("😀🚀!".into()))
            .unwrap_err()
            .to_string();
    assert!(
        owned_err.contains("string length 3 exceeds maximum 2"),
        "{owned_err}"
    );
    let escaped = serde_json::from_str::<BoundedString<2>>(r#""a\nb""#).unwrap_err();
    assert!(
        escaped
            .to_string()
            .contains("string length 3 exceeds maximum 2")
    );
    assert!(
        serde_json::from_str::<BoundedString<2>>("123")
            .unwrap_err()
            .to_string()
            .contains("a string with at most 2 Unicode scalar values")
    );
    assert!(
        serde_json::from_str::<BoundedString<0>>(r#""""#)
            .unwrap()
            .is_empty()
    );
    let repeated: BoundedMap<String, i32, 1> = serde_json::from_str(r#"{"eu":1,"eu":2}"#).unwrap();
    assert_eq!(repeated.get("eu"), Some(&2));
    let error = serde_json::from_str::<BoundedVec<i32, 2>>("[1,2,3,invalid]").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("sequence length 3 exceeds maximum 2")
    );
    assert!(
        serde_json::from_str::<BoundedVec<i32, 0>>("[]")
            .unwrap()
            .is_empty()
    );
    assert!(
        serde_json::from_str::<BoundedMap<String, i32, 0>>("{}")
            .unwrap()
            .is_empty()
    );
    assert!(
        serde_json::from_str::<BoundedVec<i32, 2>>("{}")
            .unwrap_err()
            .to_string()
            .contains("a sequence with at most 2 elements")
    );
    assert!(
        serde_json::from_str::<BoundedMap<String, i32, 2>>("[]")
            .unwrap_err()
            .to_string()
            .contains("a map with at most 2 entries")
    );
}
