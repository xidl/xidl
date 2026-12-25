use super::*;

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Payload {
    name: String,
    age: u32,
}

#[test]
fn json_factory_round_trip() {
    let payload = Payload {
        name: "alice".to_string(),
        age: 3,
    };
    let bytes = SerializeFactory::new("application/json")
        .to_vec(&payload)
        .unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(wire, serde_json::json!({ "name": "alice", "age": 3 }));
    let decoded: Payload = DeserializeFactory::new("application/json")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, payload);
}

#[test]
fn form_factory_round_trip() {
    let payload = Payload {
        name: "alice".to_string(),
        age: 3,
    };
    let bytes = SerializeFactory::new("application/x-www-form-urlencoded")
        .to_vec(&payload)
        .unwrap();
    assert_eq!(bytes, b"name=alice&age=3");
    let decoded: Payload = DeserializeFactory::new("application/x-www-form-urlencoded")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, payload);
}

#[test]
fn plain_factory_round_trip() {
    let payload = "hello world".to_string();
    let bytes = SerializeFactory::new("text/plain")
        .to_vec(&payload)
        .unwrap();
    assert_eq!(bytes, b"hello world");
    let decoded: String = DeserializeFactory::new("text/plain")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, payload);

    let age = 42u32;
    let bytes = SerializeFactory::new("text/plain").to_vec(&age).unwrap();
    assert_eq!(bytes, b"42");
    let decoded: u32 = DeserializeFactory::new("text/plain")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, age);

    let opt_age: Option<u32> = None;
    let bytes = SerializeFactory::new("text/plain")
        .to_vec(&opt_age)
        .unwrap();
    assert_eq!(bytes, b"");
    let decoded: Option<u32> = DeserializeFactory::new("text/plain")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, None);
}

#[cfg(feature = "msgpack")]
#[test]
fn msgpack_factory_round_trip() {
    let payload = Payload {
        name: "alice".to_string(),
        age: 3,
    };
    let bytes = SerializeFactory::new("application/msgpack")
        .to_vec(&payload)
        .unwrap();
    assert_eq!(rmp_serde::from_slice::<Payload>(&bytes).unwrap(), payload);
    assert!(serde_json::from_slice::<Payload>(&bytes).is_err());
    let decoded: Payload = DeserializeFactory::new("application/msgpack")
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, payload);

    let bytes = SerializeFactory::try_new("Application/MsgPack; version=1")
        .unwrap()
        .to_vec(&payload)
        .unwrap();
    assert_eq!(rmp_serde::from_slice::<Payload>(&bytes).unwrap(), payload);
    let decoded: Payload = DeserializeFactory::try_new("application/msgpack; version=1")
        .unwrap()
        .from_slice(&bytes)
        .unwrap();
    assert_eq!(decoded, payload);
}

#[test]
fn factories_normalize_parameterized_media_types() {
    let payload = Payload {
        name: "alice".to_string(),
        age: 3,
    };
    let serializer = SerializeFactory::try_new("Application/JSON; charset=UTF-8").unwrap();
    assert_eq!(serializer.mime(), "Application/JSON; charset=UTF-8");
    let bytes = serializer.to_vec(&payload).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        serde_json::json!({ "name": "alice", "age": 3 })
    );

    let deserializer = DeserializeFactory::try_new("application/json; charset=utf-8").unwrap();
    assert_eq!(deserializer.mime(), "application/json; charset=utf-8");
    let decoded: Payload = deserializer.from_slice(&bytes).unwrap();
    assert_eq!(decoded, payload);

    let form_bytes = SerializeFactory::new("application/x-www-form-urlencoded; charset=utf-8")
        .to_vec(&payload)
        .unwrap();
    assert_eq!(form_bytes, b"name=alice&age=3");
    let form_decoded: Payload =
        DeserializeFactory::new("application/x-www-form-urlencoded; charset=utf-8")
            .from_slice(&form_bytes)
            .unwrap();
    assert_eq!(form_decoded, payload);

    let text_bytes = SerializeFactory::new("text/plain; charset=utf-8")
        .to_vec(&"hello")
        .unwrap();
    assert_eq!(text_bytes, b"hello");
    let text_decoded: String = DeserializeFactory::new("TEXT/PLAIN; charset=utf-8")
        .from_slice(&text_bytes)
        .unwrap();
    assert_eq!(text_decoded, "hello");
}

#[test]
fn factories_reject_unsupported_parameterized_media_types() {
    let err = SerializeFactory::try_new("image/png; charset=utf-8").unwrap_err();
    assert_eq!(err.code, 415);
    assert_eq!(
        err.message,
        "unsupported mime type: image/png; charset=utf-8"
    );

    let err = DeserializeFactory::try_new("image/png; charset=utf-8").unwrap_err();
    assert_eq!(err.code, 415);
    assert_eq!(
        err.message,
        "unsupported mime type: image/png; charset=utf-8"
    );

    let deferred_ser = SerializeFactory::new("image/png")
        .to_vec(&"data")
        .unwrap_err();
    assert_eq!(deferred_ser.code, 415);
    assert_eq!(
        deferred_ser.message,
        "serialize unsupported mime type: image/png"
    );

    let deferred_de = DeserializeFactory::new("image/png")
        .from_slice::<String>(b"data")
        .unwrap_err();
    assert_eq!(deferred_de.code, 415);
    assert_eq!(
        deferred_de.message,
        "deserialize unsupported mime type: image/png"
    );
}

#[test]
fn factories_report_serialize_and_deserialize_failures() {
    let payload = Payload {
        name: "alice".to_string(),
        age: 3,
    };
    let ser_err = SerializeFactory::new("text/plain")
        .to_vec(&payload)
        .unwrap_err();
    assert_eq!(ser_err.code, 500);
    assert!(ser_err.message.starts_with("serialize text/plain failed:"));

    let json_err = DeserializeFactory::new("application/json")
        .from_slice::<Payload>(b"{invalid")
        .unwrap_err();
    assert_eq!(json_err.code, 400);
    assert!(
        json_err
            .message
            .starts_with("deserialize application/json failed:")
    );

    let utf8_err = DeserializeFactory::new("text/plain")
        .from_slice::<String>(b"\xff\xfe")
        .unwrap_err();
    assert_eq!(utf8_err.code, 400);
    assert!(
        utf8_err
            .message
            .starts_with("deserialize text/plain failed:")
    );

    let parse_err = DeserializeFactory::new("text/plain")
        .from_slice::<u32>(b"not-a-number")
        .unwrap_err();
    assert_eq!(parse_err.code, 400);
    assert!(
        parse_err
            .message
            .starts_with("deserialize text/plain failed:")
    );
}

#[cfg(not(feature = "msgpack"))]
#[test]
fn msgpack_rejected_when_feature_disabled() {
    let err = SerializeFactory::try_new("application/msgpack").unwrap_err();
    assert_eq!(err.code, 415);
    assert_eq!(err.message, "unsupported mime type: application/msgpack");
    let err = DeserializeFactory::try_new("application/msgpack; charset=utf-8").unwrap_err();
    assert_eq!(err.code, 415);
    assert_eq!(
        err.message,
        "unsupported mime type: application/msgpack; charset=utf-8"
    );
}
