#![cfg(all(feature = "gen-rust-axum", feature = "gen-typescript-rest"))]

use std::{collections::HashMap, path::Path};

const MODULE_MATCHING_VERSION: &str = r#"
@version enum V { v1, v2 };
typedef long Identifier;
const long WIDTH = 2;
module v1 {
    typedef string Identifier;
    const long WIDTH = 3;
    struct Base { ::v1::Identifier id; };
};
struct Payload : ::v1::Base { long parts[::v1::WIDTH]; };
interface Store {
    @post(path="/payload") ::Payload save(@body ::Payload value);
};
"#;

fn top_level_block<'a>(source: &'a str, marker: &str, sibling_prefix: &str) -> &'a str {
    source
        .split_once(marker)
        .unwrap_or_else(|| panic!("missing block {marker}\n{source}"))
        .1
        .split(sibling_prefix)
        .next()
        .expect("block body")
}

#[test]
fn source_modules_named_like_versions_are_not_unwrapped_twice() {
    let rust_files = xidlc::driver::Generator::new("rust-axum".into())
        .generate_from_idl(
            MODULE_MATCHING_VERSION,
            Path::new("roots.idl"),
            HashMap::new(),
        )
        .expect("rust-axum keeps root source module and version wrapper distinct");
    assert_eq!(rust_files.len(), 1);
    let rust = rust_files[0].content();
    assert!(
        !rust.contains("[i32; 2]"),
        "must use ::v1::WIDTH (3), not root WIDTH (2)"
    );
    for version in ["v1", "v2"] {
        let version_body = top_level_block(rust, &format!("\npub mod {version} {{"), "\npub mod ");
        assert!(
            version_body.contains("pub type Identifier = i32;"),
            "{version}: missing root Identifier"
        );
        assert!(
            version_body.contains("pub base: v1::Base,"),
            "{version}: Payload lost v1::Base"
        );
        assert!(
            version_body.contains("pub parts: [i32; 3],"),
            "{version}: Payload lost ::v1::WIDTH"
        );
        let inner_v1 = version_body
            .split("pub mod v1 {")
            .nth(1)
            .unwrap_or_else(|| panic!("{version} collapsed inner pub mod v1\n{version_body}"));
        assert!(
            inner_v1.contains("pub type Identifier = String;"),
            "{version}::v1 lost String alias"
        );
        assert!(
            inner_v1.contains("pub id: Identifier,"),
            "{version}::v1::Base lost local Identifier"
        );
    }

    let ts_files = xidlc::driver::Generator::new("typescript-rest".into())
        .generate_from_idl(
            MODULE_MATCHING_VERSION,
            Path::new("roots.idl"),
            HashMap::new(),
        )
        .expect("typescript-rest keeps root source module and version wrapper distinct");
    let ts_types = ts_files
        .iter()
        .find(|file| file.path() == "roots.d.ts")
        .expect("roots.d.ts")
        .content();
    let ts_zod = ts_files
        .iter()
        .find(|file| file.path() == "roots.zod.ts")
        .expect("roots.zod.ts")
        .content();
    assert!(
        !ts_zod.contains(".length(2)"),
        "zod must use ::v1::WIDTH (3), not root WIDTH (2)"
    );
    for version in ["v1", "v2"] {
        let dts_body = top_level_block(
            ts_types,
            &format!("\nexport namespace {version} {{"),
            "\nexport namespace ",
        );
        assert!(
            dts_body.contains("export type Identifier = number;"),
            "{version}: missing root Identifier"
        );
        assert!(
            dts_body.contains(&format!("extends $xidl_root.{version}.v1.Base")),
            "{version}: Payload lost nested v1.Base"
        );
        let dts_inner_v1 = dts_body
            .split_once("    export namespace v1 {")
            .unwrap_or_else(|| panic!("{version} collapsed inner namespace v1\n{dts_body}"))
            .1;
        assert!(
            dts_inner_v1.contains("export type Identifier = string;"),
            "{version}.v1 lost string alias"
        );
        assert!(
            dts_inner_v1.contains(&format!("id: $xidl_root.{version}.v1.Identifier;")),
            "{version}.v1.Base lost qualified Identifier"
        );

        let zod_body = top_level_block(
            ts_zod,
            &format!("\n    export namespace {version} {{"),
            "\n    export namespace v2 {",
        );
        assert!(
            zod_body.contains("\n    export namespace v1 {"),
            "{version} collapsed inner namespace v1 in zod"
        );
        assert!(
            zod_body.contains(".length(3)"),
            "{version} lost ::v1::WIDTH length(3) in zod"
        );
        assert!(
            zod_body.contains(&format!("$xidl_root.{version}.v1.IdentifierSchema")),
            "{version} lost nested v1.IdentifierSchema"
        );
    }
}
