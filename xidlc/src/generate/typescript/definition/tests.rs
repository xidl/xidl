use std::collections::HashMap;

use crate::generate::typescript::TypescriptRenderer;

use super::render_typescript;

#[test]
fn types_only_output_ignores_interface_rooted_references() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        struct Payload { string id; };
        interface Api {
            ::Payload read(in ::Payload value, out ::Payload previous);
        };
        "#,
    )
    .expect("rooted interface IDL");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR");
    let mut renderer = TypescriptRenderer::new().expect("renderer");
    renderer.extend(&HashMap::new());
    let output = render_typescript(&spec, "scope", &renderer).expect("models only");
    assert!(!output.types.contains("$xidl_root"));
    assert!(!output.zod.contains("$xidl_root"));
}
