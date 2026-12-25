use super::ParameterLocation;

#[test]
fn parameter_location_parse_format_and_name_matching() {
    assert_eq!(
        ParameterLocation::parse("HEADER"),
        Some(ParameterLocation::Header)
    );
    assert_eq!(
        ParameterLocation::parse("query"),
        Some(ParameterLocation::Query)
    );
    assert_eq!(
        ParameterLocation::parse("Cookie"),
        Some(ParameterLocation::Cookie)
    );
    assert_eq!(ParameterLocation::parse("path"), None);

    assert_eq!(ParameterLocation::Header.as_str(), "header");
    assert_eq!(ParameterLocation::Query.as_str(), "query");
    assert_eq!(ParameterLocation::Cookie.as_str(), "cookie");

    assert!(ParameterLocation::Header.names_equal("X-Api-Version", "x-api-version"));
    assert!(!ParameterLocation::Header.names_equal("X-Api-Version", "X-Other"));
    assert!(!ParameterLocation::Query.names_equal("Version", "version"));
    assert!(ParameterLocation::Query.names_equal("version", "version"));
    assert!(!ParameterLocation::Cookie.names_equal("Session", "session"));
    assert!(ParameterLocation::Cookie.names_equal("session", "session"));
}
