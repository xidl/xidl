use crate::driver::generate_from_source;
use std::collections::HashMap;

#[test]
fn go_rest_pascal_cases_alphanumeric_interface_prefixes() {
    let idl = r#"
        interface E2ePathSever {
            @get(path = "/items/{id}")
            string op_with_path(in string id);
        };
    "#;

    let files = generate_from_source("go-rest", idl, HashMap::new()).expect("generate go-rest");
    let http_file = files
        .iter()
        .find(|file| file.path().ends_with("_http.go"))
        .expect("go-rest http output");

    assert!(
        http_file
            .content()
            .contains("type E2EPathSeverOpWithPathRequest struct"),
        "expected PascalCase request struct name, got:\n{}",
        http_file.content()
    );
    assert!(
        http_file
            .content()
            .contains("type E2EPathSeverOpWithPathResponse struct"),
        "expected PascalCase response struct name, got:\n{}",
        http_file.content()
    );
}
