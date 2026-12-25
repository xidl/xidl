use super::super::Generator;
use super::super::generate_session::CodegenSession;
use super::super::session_pool::SessionPool;
use crate::error::IdlcResult;
use crate::generate::BuiltinCodegen;
use crate::jsonrpc::{Artifact, ArtifactFile, CodegenInput};
use crate::units::UnitGraph;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use xidl_parser::hir::ParserProperties;

struct RawContentCodegen {
    scope: Option<&'static str>,
    files: &'static [(&'static str, &'static str)],
}

impl BuiltinCodegen for RawContentCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".into())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        let mut properties = ParserProperties::new();
        if let Some(scope) = self.scope {
            properties.insert("generation_scope".into(), scope.into());
        }
        Ok(properties)
    }

    fn generate(
        &self,
        _input: CodegenInput,
        _path: String,
        _props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        Ok(self
            .files
            .iter()
            .map(|(path, content)| {
                Artifact::new_file(ArtifactFile {
                    path: (*path).to_owned(),
                    content: (*content).to_owned(),
                })
            })
            .collect())
    }
}

fn raw_content_generator(
    lang: &str,
    scope: Option<&'static str>,
    files: &'static [(&'static str, &'static str)],
) -> Generator {
    Generator::with_sessions(
        lang.to_owned(),
        SessionPool::with_spawner(Box::new(move |_session_lang: &str| {
            Ok(CodegenSession::from_builtin(Box::new(RawContentCodegen {
                scope,
                files,
            })))
        })),
    )
}

#[test]
fn unit_and_compilation_generators_strip_whitespace_only_lines() {
    const RAW_FILES: &[(&str, &str)] = &[
        ("lf.txt", "header\n    \n\t\n    indented\n   "),
        ("crlf.txt", "header\r\n \t \r\nbody\r\n   "),
    ];
    const EXPECTED: &[(&str, &str)] = &[
        ("lf.txt", "header\n\n\n    indented\n"),
        ("crlf.txt", "header\r\n\r\nbody\r\n"),
    ];

    let mut unit_gen = raw_content_generator("custom-unit", None, RAW_FILES);
    let unit_files = unit_gen
        .generate_from_idl(
            "struct Item { long id; };",
            Path::new("item.idl"),
            HashMap::new(),
        )
        .expect("generate unit artifacts");
    let unit_actual: Vec<(&str, &str)> = unit_files
        .iter()
        .map(|file| (file.path(), file.content()))
        .collect();
    assert_eq!(unit_actual, EXPECTED);

    let mut compilation_gen = raw_content_generator("custom-docs", Some("compilation"), RAW_FILES);
    let props = compilation_gen
        .get_properties_for_lang()
        .expect("probe compilation properties");
    let root = tempfile::tempdir().expect("temporary compilation root");
    let first = root.path().join("item.idl");
    std::fs::write(&first, "struct Item { long id; };").expect("write compilation input");
    let roots = vec![first];
    let graph = UnitGraph::build(&roots, &BTreeMap::new()).expect("build unit graph");
    let compilation_files = compilation_gen
        .generate_compilation(&graph, props, &roots)
        .expect("generate compilation artifacts");
    let compilation_actual: Vec<(&str, &str)> = compilation_files
        .iter()
        .map(|file| (file.path(), file.content()))
        .collect();
    assert_eq!(compilation_actual, EXPECTED);
}

#[cfg(all(feature = "gen-typescript", feature = "gen-go"))]
#[test]
fn builtin_generators_emit_no_whitespace_only_lines() {
    // `struct` exercises blank template lines in `struct.zod.ts.j2`;
    // `union` exercises blank template lines in `union.go.j2`.
    let source = "\
struct Point { long x; long y; };
union Choice switch (long) { case 1: long a; default: string b; };
";
    let targets: [(&str, &[&str]); 2] = [
        ("typescript", &["point.d.ts", "point.zod.ts"]),
        ("go", &["point.go"]),
    ];

    for (lang, expected_paths) in targets {
        let files = Generator::new(lang.to_owned())
            .generate_from_idl(source, Path::new("point.idl"), HashMap::new())
            .expect("generate builtin target");
        let actual_paths: Vec<&str> = files.iter().map(|file| file.path()).collect();
        assert_eq!(
            actual_paths, expected_paths,
            "{lang} output file set changed"
        );

        for file in files {
            assert!(
                file.content().contains("Point") && file.content().contains("Choice"),
                "{lang} file {} is missing expected generated declarations",
                file.path()
            );
            for (index, line) in file.content().lines().enumerate() {
                assert!(
                    line.is_empty() || !line.bytes().all(|byte| matches!(byte, b' ' | b'\t')),
                    "{lang} file {} line {} contains only whitespace: {:?}",
                    file.path(),
                    index + 1,
                    line
                );
            }
        }
    }
}
