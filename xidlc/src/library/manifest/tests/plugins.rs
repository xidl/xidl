//! `[plugins]` manifest parsing and validation.

use super::{invalid_field, parse, parse_err};
use crate::library::{ManifestError, PluginPin, PluginRepo, PluginSpec};
use semver::{Version, VersionReq};

#[test]
fn parses_plugin_entries() {
    let manifest = parse(
        r#"
name = "billing"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@0.3.0"
json-schema = "community/xidl-json-schema@^0.3.0"
range = "community/xidl-json-schema@>=0.3.0"
my-gen = { src = "github.com/acme/xidl-my-gen", tag = "v1.0.0" }
custom-bin = { src = "https://github.com/acme/my-repo.git", tag = "v1.0.0", bin = "xidl-custom" }
dev-docs = { path = "../xidl-community/target/release/xidl-http-docs" }
"#,
    );

    match &manifest.plugins()["docs"] {
        PluginSpec::Community { bin, pin } => {
            assert_eq!(bin, "xidl-http-docs");
            assert_eq!(pin, &PluginPin::Exact(Version::new(0, 3, 0)));
        }
        other => panic!("expected a community plugin, got {other:?}"),
    }
    assert_eq!(
        manifest.plugins()["json-schema"].pin(),
        Some(&PluginPin::Requirement(
            VersionReq::parse("^0.3.0").unwrap()
        ))
    );
    assert_eq!(
        manifest.plugins()["range"].pin(),
        Some(&PluginPin::Requirement(
            VersionReq::parse(">=0.3.0").unwrap()
        ))
    );

    let my_gen = &manifest.plugins()["my-gen"];
    let repo = my_gen.repo().expect("github repo");
    assert_eq!(repo.host(), "github.com");
    assert_eq!(repo.owner(), "acme");
    assert_eq!(repo.repo(), "xidl-my-gen");
    assert_eq!(my_gen.tag(), Some("v1.0.0"));
    assert_eq!(my_gen.bin(), Some("xidl-my-gen"));

    assert_eq!(manifest.plugins()["custom-bin"].bin(), Some("xidl-custom"));
    assert_eq!(
        manifest.plugins()["custom-bin"]
            .repo()
            .map(PluginRepo::repo),
        Some("my-repo")
    );
    assert_eq!(
        manifest.plugins()["dev-docs"].path(),
        Some("../xidl-community/target/release/xidl-http-docs")
    );
}

#[test]
fn rejects_invalid_plugin_entries() {
    let cases = [
        (
            "docs = \"xidl-http-docs@0.3.0\"\n",
            "plugins.docs",
            "must start with `community/`",
        ),
        (
            "docs = \"community/xidl-http-docs\"\n",
            "plugins.docs",
            "missing `@<version>`",
        ),
        (
            "docs = \"community/xidl-http-docs@\"\n",
            "plugins.docs",
            "missing `@<version>`",
        ),
        (
            "docs = \"community/xidl-http-docs@not-a-version\"\n",
            "plugins.docs",
            "not a semantic version",
        ),
        (
            "docs = \"community/../xidl-http-docs@0.3.0\"\n",
            "plugins.docs",
            "path separators or `..`",
        ),
        (
            "docs = \"community/nested/xidl-http-docs@0.3.0\"\n",
            "plugins.docs",
            "path separators or `..`",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen\" }\n",
            "plugins.my-gen",
            "needs `tag`",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen/crate\", tag = \"v1.0.0\" }\n",
            "plugins.my-gen",
            "no extra path",
        ),
        (
            "my-gen = { src = \"  \", tag = \"v1.0.0\" }\n",
            "plugins.my-gen.src",
            "must not be empty",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen\", tag = \"../v1\" }\n",
            "plugins.my-gen.tag",
            "path separators or `..`",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen\", tag = \"v1.0.0\", \
             path = \"../bin\" }\n",
            "plugins.my-gen",
            "both `src` and `path`",
        ),
        (
            "dev-docs = { path = \"../bin\", tag = \"v1.0.0\" }\n",
            "plugins.dev-docs",
            "cannot declare `tag` or `bin`",
        ),
        (
            "dev-docs = { path = \"../bin\", bin = \"xidl-custom\" }\n",
            "plugins.dev-docs",
            "cannot declare `tag` or `bin`",
        ),
        (
            "dev-docs = { path = \"  \" }\n",
            "plugins.dev-docs.path",
            "must not be empty",
        ),
        (
            "\"   \" = { path = \"../bin\" }\n",
            "plugins.   ",
            "must not be empty",
        ),
        (
            "rust = { path = \"../xidlc\" }\n",
            "plugins.rust",
            "shadows a built-in compiler target",
        ),
        (
            "openapi = \"community/xidl-http-docs@0.3.0\"\n",
            "plugins.openapi",
            "shadows a built-in compiler target",
        ),
        (
            "ts = { path = \"../ts-plugin\" }\n",
            "plugins.ts",
            "shadows a built-in compiler target",
        ),
        (
            "empty = {}\n",
            "plugins.empty",
            "needs exactly one of `src` or `path`",
        ),
        (
            "my-gen = { src = \"http://github.com/acme/xidl-my-gen\", tag = \"v1.0.0\" }\n",
            "plugins.my-gen",
            "must be `github.com/owner/repo` or `https://github.com/owner/repo`",
        ),
        (
            "my-gen = { src = \"gitlab.com/acme/xidl-my-gen\", tag = \"v1.0.0\" }\n",
            "plugins.my-gen",
            "no extra path",
        ),
        (
            "my-gen = { src = \"github.com/acme\", tag = \"v1.0.0\" }\n",
            "plugins.my-gen",
            "no extra path",
        ),
        (
            "my-gen = { src = \"github.com/../xidl-my-gen\", tag = \"v1.0.0\" }\n",
            "plugins.my-gen",
            "empty owner or repo",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen\", tag = \"   \" }\n",
            "plugins.my-gen.tag",
            "must not be empty",
        ),
        (
            "my-gen = { src = \"github.com/acme/xidl-my-gen\", tag = \"v1.0.0\", \
             bin = \"../evil\" }\n",
            "plugins.my-gen.bin",
            "path separators or `..`",
        ),
        (
            "\"a/b\" = { src = \"github.com/acme/xidl-my-gen\", tag = \"v1.0.0\" }\n",
            "plugins.a/b",
            "path separators or `..`",
        ),
    ];

    for (entry, field, reason) in cases {
        let error = parse_err(&format!(
            "name = \"billing\"\nversion = \"1.0.0\"\n\n[plugins]\n{entry}"
        ));
        assert_eq!(invalid_field(&error), field, "{error}");
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[test]
fn rejects_unknown_plugin_field() {
    let error = parse_err(
        "name = \"billing\"\nversion = \"1.0.0\"\n\n[plugins]\n\
         dev-docs = { path = \"../bin\", extra = true }\n",
    );
    assert!(
        matches!(error, ManifestError::Deserialize { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("extra"), "{error}");
}
