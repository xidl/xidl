use super::HttpMethod;

#[test]
fn http_method_roundtrips_case_and_serde() {
    let cases = [
        (HttpMethod::Get, "GET", "get"),
        (HttpMethod::Post, "POST", "post"),
        (HttpMethod::Put, "PUT", "put"),
        (HttpMethod::Patch, "PATCH", "patch"),
        (HttpMethod::Delete, "DELETE", "delete"),
        (HttpMethod::Head, "HEAD", "head"),
        (HttpMethod::Options, "OPTIONS", "options"),
    ];
    for (method, upper, lower) in cases {
        assert_eq!(method.as_str(), upper);
        assert_eq!(method.as_lower_str(), lower);
        assert_eq!(HttpMethod::parse(upper), Some(method));
        assert_eq!(HttpMethod::parse(lower), Some(method));
        let encoded = serde_json::to_string(&method).expect("serialize http method");
        let decoded: HttpMethod = serde_json::from_str(&encoded).expect("deserialize http method");
        assert_eq!(decoded, method);
    }
    assert_eq!(HttpMethod::parse("TRACE"), None);
}
